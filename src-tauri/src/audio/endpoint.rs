//! Un dispositivo concreto (salida o entrada): su volumen y silencio de
//! Windows, su medidor de nivel y las sesiones de apps que lo usan.
//!
//! [`OpenStream`] abre el micrófono SIN leer el audio: Windows solo calcula el
//! nivel de un micrófono mientras alguien lo tiene abierto, así que Mixer lo
//! abre (solo con su ventana enfocada) para que el medidor funcione. Nunca se
//! pide `IAudioCaptureClient`, la única interfaz que entrega las muestras:
//! Mixer no puede leer, grabar ni guardar lo que se dice.

use std::marker::PhantomData;

use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_EnumeratorName;
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioMeterInformation,
};
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_NOPERSIST, IAudioClient, IMMDevice, WAVEFORMATEX,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{CLSCTX_ALL, CoTaskMemFree, STGM_READ};

use super::com::{CoTaskMemString, ComThread};
use super::error::Context;
use super::notify::{AudioEvent, EndpointVolumeCallback, EventSink};
use super::sessions::{DeviceSessions, MIXER_EVENT_CONTEXT};
use super::{AudioError, AudioResult};

/// Buffer del micrófono abierto (100 ms, en unidades de 100 ns). No se lee
/// nunca: solo hace falta que el flujo exista.
const STREAM_BUFFER: i64 = 1_000_000;

/// Un dispositivo abierto por id. No es `Send`.
pub struct Endpoint<'com> {
    pub id: String,
    device: IMMDevice,
    _com: PhantomData<&'com ComThread>,
}

impl<'com> Endpoint<'com> {
    pub(crate) fn new(id: String, device: IMMDevice) -> Self {
        Self {
            id,
            device,
            _com: PhantomData,
        }
    }

    pub(crate) fn device(&self) -> &IMMDevice {
        &self.device
    }

    /// Las sesiones de apps en este dispositivo (sin avisos).
    pub fn sessions(&self) -> AudioResult<DeviceSessions<'com>> {
        DeviceSessions::open(self.id.clone(), &self.device, None)
    }

    /// ¿Es un dispositivo Bluetooth? Abrir el micrófono de unos audífonos
    /// Bluetooth los pasa al perfil de llamada (sonido de peor calidad), así
    /// que Mixer no lo hace. Si no se puede leer, se supone que no.
    pub fn is_bluetooth(&self) -> bool {
        self.enumerator().is_some_and(|name| {
            name.get(..3)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("BTH"))
        })
    }

    /// Bus por el que Windows enumera el dispositivo (p. ej. "USB", "BTHENUM").
    fn enumerator(&self) -> Option<String> {
        // SAFETY: `device` es válido; STGM_READ es acceso de solo lectura.
        let store = unsafe { self.device.OpenPropertyStore(STGM_READ) }.ok()?;
        // SAFETY: `store` es válido y la clave es una constante de Windows.
        // El PROPVARIANT devuelto se libera solo (Drop llama a PropVariantClear).
        let value = unsafe { store.GetValue(&PKEY_Device_EnumeratorName) }.ok()?;
        // SAFETY: `value` es un PROPVARIANT inicializado; la cadena resultante
        // se reserva con CoTaskMemAlloc y pasa a `CoTaskMemString`.
        let text = unsafe { PropVariantToStringAlloc(&value) }.ok()?;
        // SAFETY: ver arriba: cadena de CoTaskMemAlloc que ahora es nuestra.
        Some(unsafe { CoTaskMemString::from_raw(text) }.to_string_lossy())
    }

    /// Volumen y silencio de Windows de este dispositivo. Con `watch`, manda
    /// ese aviso cuando otro programa (o Windows) los cambia.
    pub fn volume(
        &self,
        watch: Option<(&EventSink, AudioEvent)>,
    ) -> AudioResult<EndpointVolume<'com>> {
        // SAFETY: `device` es un IMMDevice vivo; sin parámetros de activación.
        let inner: IAudioEndpointVolume = unsafe { self.device.Activate(CLSCTX_ALL, None) }
            .ctx("Activate(IAudioEndpointVolume)")?;
        let callback = match watch {
            None => None,
            Some((sink, event)) => {
                let callback: IAudioEndpointVolumeCallback =
                    EndpointVolumeCallback::new(sink.clone(), event).into();
                // SAFETY: `inner` está vivo y Windows retiene `callback`
                // (AddRef) mientras esté registrado.
                unsafe { inner.RegisterControlChangeNotify(&callback) }
                    .ctx("RegisterControlChangeNotify")?;
                Some(callback)
            }
        };
        Ok(EndpointVolume {
            inner,
            callback,
            _com: PhantomData,
        })
    }

    /// Medidor de nivel del dispositivo.
    pub fn meter(&self) -> AudioResult<EndpointMeter<'com>> {
        // SAFETY: `device` es un IMMDevice vivo; sin parámetros de activación.
        let inner: IAudioMeterInformation = unsafe { self.device.Activate(CLSCTX_ALL, None) }
            .ctx("Activate(IAudioMeterInformation)")?;
        Ok(EndpointMeter {
            inner,
            _com: PhantomData,
        })
    }

    /// Abre el dispositivo sin leer su audio (ver el comentario del módulo).
    /// Se cierra al soltar el [`OpenStream`].
    pub fn open_stream(&self) -> AudioResult<OpenStream<'com>> {
        // SAFETY: `device` es un IMMDevice vivo; sin parámetros de activación.
        let client: IAudioClient =
            unsafe { self.device.Activate(CLSCTX_ALL, None) }.ctx("Activate(IAudioClient)")?;
        // SAFETY: `client` está vivo. Devuelve un WAVEFORMATEX reservado con
        // CoTaskMemAlloc que pasa a ser nuestro (se libera abajo).
        let format = unsafe { client.GetMixFormat() }.ctx("GetMixFormat")?;
        let format = MixFormat(format);
        // SAFETY: `client` está vivo y sin inicializar; `format.0` apunta al
        // formato que Windows acaba de dar y vive hasta el final de la función.
        // NOPERSIST: Windows no recuerda volumen ni silencio de esta sesión.
        unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_NOPERSIST,
                STREAM_BUFFER,
                0,
                format.0,
                None,
            )
        }
        .ctx("IAudioClient::Initialize")?;
        // SAFETY: `client` está inicializado.
        unsafe { client.Start() }.ctx("IAudioClient::Start")?;
        Ok(OpenStream {
            client,
            _com: PhantomData,
        })
    }
}

/// Formato que devuelve `GetMixFormat`; se libera al soltarlo.
struct MixFormat(*mut WAVEFORMATEX);

impl Drop for MixFormat {
    fn drop(&mut self) {
        // SAFETY: el puntero vino de `GetMixFormat` (CoTaskMemAlloc) y solo se
        // libera aquí, una vez. CoTaskMemFree acepta nulo.
        unsafe { CoTaskMemFree(Some(self.0 as *const _)) };
    }
}

/// Volumen y silencio de Windows de un dispositivo.
pub struct EndpointVolume<'com> {
    inner: IAudioEndpointVolume,
    callback: Option<IAudioEndpointVolumeCallback>,
    _com: PhantomData<&'com ComThread>,
}

impl EndpointVolume<'_> {
    /// Volumen 0..1 (la misma escala que muestra Windows).
    pub fn level(&self) -> AudioResult<f32> {
        // SAFETY: `inner` está vivo.
        unsafe { self.inner.GetMasterVolumeLevelScalar() }.ctx("GetMasterVolumeLevelScalar")
    }

    pub fn muted(&self) -> AudioResult<bool> {
        // SAFETY: `inner` está vivo.
        Ok(unsafe { self.inner.GetMute() }.ctx("GetMute")?.as_bool())
    }

    pub fn set_level(&self, level: f32) -> AudioResult<()> {
        if !level.is_finite() || !(0.0..=1.0).contains(&level) {
            return Err(AudioError::InvalidVolume(level));
        }
        // SAFETY: `inner` está vivo; el GUID de contexto marca el cambio como
        // nuestro (el aviso lo ignora) y la API solo lo lee durante la llamada.
        unsafe {
            self.inner
                .SetMasterVolumeLevelScalar(level, &MIXER_EVENT_CONTEXT)
        }
        .ctx("SetMasterVolumeLevelScalar")
    }

    pub fn set_muted(&self, muted: bool) -> AudioResult<()> {
        // SAFETY: igual que en `set_level`.
        unsafe { self.inner.SetMute(muted, &MIXER_EVENT_CONTEXT) }.ctx("SetMute")
    }
}

impl Drop for EndpointVolume<'_> {
    fn drop(&mut self) {
        if let Some(callback) = &self.callback {
            // SAFETY: `callback` se registró en este mismo `inner` y nunca se
            // suelta desde un callback. Si falla, no hay nada que hacer.
            let _ = unsafe { self.inner.UnregisterControlChangeNotify(callback) };
        }
    }
}

/// Medidor de nivel de un dispositivo.
pub struct EndpointMeter<'com> {
    inner: IAudioMeterInformation,
    _com: PhantomData<&'com ComThread>,
}

impl EndpointMeter<'_> {
    /// Pico 0..1 del último intervalo.
    pub fn peak(&self) -> AudioResult<f32> {
        // SAFETY: `inner` está vivo.
        unsafe { self.inner.GetPeakValue() }.ctx("GetPeakValue")
    }
}

/// Un micrófono abierto sin leer su audio. Al soltarlo se detiene y se cierra.
pub struct OpenStream<'com> {
    client: IAudioClient,
    _com: PhantomData<&'com ComThread>,
}

impl OpenStream<'_> {
    /// `false` si el flujo dejó de servir (p. ej. AUDCLNT_E_DEVICE_INVALIDATED
    /// tras cambiar el formato del micrófono o reiniciarse el audio de Windows).
    pub fn is_alive(&self) -> bool {
        // SAFETY: `client` está inicializado; solo consulta un contador.
        unsafe { self.client.GetCurrentPadding() }.is_ok()
    }
}

impl Drop for OpenStream<'_> {
    fn drop(&mut self) {
        // SAFETY: `client` se inicializó y arrancó en `open_stream`. Si falla
        // (p. ej. el dispositivo ya no existe) no hay nada que hacer; el Release
        // de `client` cierra el flujo de todos modos.
        let _ = unsafe { self.client.Stop() };
    }
}
