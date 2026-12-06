//! Sesiones de audio por aplicación (IAudioSessionManager2) con su volumen
//! (ISimpleAudioVolume) y su nivel (IAudioMeterInformation), más los avisos
//! de Windows cuando aparecen sesiones o cambian.

use std::marker::PhantomData;

use windows::Win32::Foundation::S_OK;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, AudioSessionStateExpired, IAudioSessionControl2,
    IAudioSessionEnumerator, IAudioSessionEvents, IAudioSessionManager2, IAudioSessionNotification,
    IMMDevice, ISimpleAudioVolume,
};
use windows::Win32::System::Com::CLSCTX_ALL;
use windows::core::{GUID, Interface};

use super::com::{CoTaskMemString, ComThread};
use super::devices::DeviceEnumerator;
use super::error::Context;
use super::notify::{EventSink, SessionCreatedCallback, SessionEventsCallback};
use super::process::exe_name;
use super::{AudioError, AudioResult};

/// Contexto que Mixer pasa al cambiar volúmenes. Windows lo devuelve en las
/// notificaciones, así el motor distingue sus propios cambios de los que hace
/// el usuario desde el mezclador de Windows.
pub const MIXER_EVENT_CONTEXT: GUID = GUID::from_u128(0x6d1f3c2a_8b4e_4f7a_9c11_5e2d7a90b3c4);

/// Foto de una sesión en un momento dado.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionInfo {
    pub pid: u32,
    /// Ejecutable en minúsculas; `None` si Windows no deja consultarlo.
    pub exe: Option<String>,
    /// Dispositivo por el que suena la sesión ahora.
    pub device_id: String,
    pub volume: f32,
    pub muted: bool,
    /// Nivel pico actual, 0 a 1.
    pub peak: f32,
    /// `true` si está reproduciendo ahora mismo.
    pub active: bool,
}

/// Una sesión de una app en un dispositivo. No es `Send` y no puede vivir más
/// que su `ComThread` (tiempo de vida `'com`).
pub struct AudioSession<'com> {
    pub pid: u32,
    pub exe: Option<String>,
    pub device_id: String,
    /// Identificador único de esta sesión (proceso + dispositivo + flujo).
    pub instance_id: String,
    control: IAudioSessionControl2,
    volume: ISimpleAudioVolume,
    meter: IAudioMeterInformation,
    _com: PhantomData<&'com ComThread>,
}

impl<'com> AudioSession<'com> {
    pub fn info(&self) -> AudioResult<SessionInfo> {
        // SAFETY: las interfaces se obtuvieron de la misma sesión válida y
        // siguen vivas mientras exista `self` (vale también para las siguientes).
        let volume = unsafe { self.volume.GetMasterVolume() }.ctx("GetMasterVolume")?;
        // SAFETY: ver arriba.
        let muted = unsafe { self.volume.GetMute() }.ctx("GetMute")?.as_bool();
        Ok(SessionInfo {
            pid: self.pid,
            exe: self.exe.clone(),
            device_id: self.device_id.clone(),
            volume,
            muted,
            peak: self.peak()?,
            active: self.is_active(),
        })
    }

    /// `true` si la sesión está reproduciendo ahora mismo.
    pub fn is_active(&self) -> bool {
        // SAFETY: `control` es una interfaz viva de esta sesión.
        unsafe { self.control.GetState() }.is_ok_and(|s| s == AudioSessionStateActive)
    }

    /// Volumen actual de la sesión (0 a 1).
    pub fn volume(&self) -> AudioResult<f32> {
        // SAFETY: `volume` es una interfaz viva de esta sesión.
        unsafe { self.volume.GetMasterVolume() }.ctx("GetMasterVolume")
    }

    /// Nivel pico actual (0 a 1).
    pub fn peak(&self) -> AudioResult<f32> {
        // SAFETY: `meter` es una interfaz viva de esta sesión.
        unsafe { self.meter.GetPeakValue() }.ctx("GetPeakValue")
    }

    /// Fija el volumen de la sesión (0 a 1). Rechaza valores fuera de rango.
    pub fn set_volume(&self, volume: f32) -> AudioResult<()> {
        if !(0.0..=1.0).contains(&volume) {
            return Err(AudioError::InvalidVolume(volume));
        }
        // SAFETY: `self.volume` es una interfaz viva de esta sesión y el
        // puntero al GUID apunta a una constante promovida a 'static, válida
        // durante toda la llamada. (El rango 0..=1 se comprueba arriba solo
        // para dar un error claro; fuera de rango Windows daría E_INVALIDARG.)
        unsafe { self.volume.SetMasterVolume(volume, &MIXER_EVENT_CONTEXT) }.ctx("SetMasterVolume")
    }

    pub fn set_muted(&self, muted: bool) -> AudioResult<()> {
        // SAFETY: igual que en `set_volume`: interfaz viva y GUID 'static.
        unsafe { self.volume.SetMute(muted, &MIXER_EVENT_CONTEXT) }.ctx("SetMute")
    }

    /// Pide a Windows avisos de esta sesión (cambio de volumen, de estado o
    /// desconexión). Se dan de baja al soltar el [`SessionWatch`].
    pub fn watch(&self, sink: EventSink) -> AudioResult<SessionWatch<'com>> {
        let callback: IAudioSessionEvents = SessionEventsCallback::new(sink).into();
        // SAFETY: `control` está vivo y `callback` es un objeto COM válido que
        // Windows retiene (AddRef) mientras esté registrado.
        unsafe { self.control.RegisterAudioSessionNotification(&callback) }
            .ctx("RegisterAudioSessionNotification")?;
        Ok(SessionWatch {
            control: self.control.clone(),
            callback,
            _com: PhantomData,
        })
    }
}

/// Registro de avisos de una sesión; al soltarlo se da de baja.
pub struct SessionWatch<'com> {
    control: IAudioSessionControl2,
    callback: IAudioSessionEvents,
    _com: PhantomData<&'com ComThread>,
}

impl Drop for SessionWatch<'_> {
    fn drop(&mut self) {
        // SAFETY: `callback` se registró en este mismo `control` en `watch`, y
        // nunca se suelta desde dentro de un callback (estos solo mandan un
        // mensaje al motor), así que no hay riesgo de interbloqueo. Si falla,
        // no hay nada útil que hacer.
        let _ = unsafe {
            self.control
                .UnregisterAudioSessionNotification(&self.callback)
        };
    }
}

/// Sesiones de un dispositivo, con aviso opcional de sesiones nuevas.
/// Al soltarlo se da de baja el aviso.
pub struct DeviceSessions<'com> {
    pub device_id: String,
    manager: IAudioSessionManager2,
    created: Option<IAudioSessionNotification>,
    _com: PhantomData<&'com ComThread>,
}

impl<'com> DeviceSessions<'com> {
    /// Abre el gestor de sesiones de `device`. Con `sink`, Windows avisará
    /// cuando aparezca una sesión nueva en ese dispositivo.
    pub(crate) fn open(
        device_id: String,
        device: &IMMDevice,
        sink: Option<&EventSink>,
    ) -> AudioResult<Self> {
        // SAFETY: `device` es un IMMDevice vivo; sin parámetros de activación.
        let manager: IAudioSessionManager2 =
            unsafe { device.Activate(CLSCTX_ALL, None) }.ctx("Activate(IAudioSessionManager2)")?;

        let created = match sink {
            None => None,
            Some(sink) => {
                // Windows solo manda avisos de sesiones nuevas si antes se pidió
                // el enumerador de sesiones en este gestor (documentado en
                // IAudioSessionManager2::RegisterSessionNotification).
                // SAFETY: `manager` está vivo.
                let _ = unsafe { manager.GetSessionEnumerator() }.ctx("GetSessionEnumerator")?;
                let callback: IAudioSessionNotification =
                    SessionCreatedCallback::new(sink.clone()).into();
                // SAFETY: `manager` está vivo, este hilo es MTA (lo exige la
                // API) y Windows retiene `callback` mientras esté registrado.
                unsafe { manager.RegisterSessionNotification(&callback) }
                    .ctx("RegisterSessionNotification")?;
                Some(callback)
            }
        };
        Ok(Self {
            device_id,
            manager,
            created,
            _com: PhantomData,
        })
    }

    /// Sesiones actuales del dispositivo. Omite "Sonidos del sistema", PID 0 y
    /// sesiones caducadas; las que fallan al abrirse se saltan.
    pub fn sessions(&self) -> AudioResult<Vec<AudioSession<'com>>> {
        // SAFETY: `manager` está vivo.
        let list = unsafe { self.manager.GetSessionEnumerator() }.ctx("GetSessionEnumerator")?;
        // SAFETY: `list` está vivo.
        let count = unsafe { list.GetCount() }.ctx("IAudioSessionEnumerator::GetCount")?;
        let mut out = Vec::new();
        for i in 0..count {
            if let Ok(Some(session)) = open_session(&list, i, &self.device_id) {
                out.push(session);
            }
        }
        Ok(out)
    }
}

impl Drop for DeviceSessions<'_> {
    fn drop(&mut self) {
        if let Some(callback) = &self.created {
            // SAFETY: `callback` se registró en este mismo `manager` en `open`;
            // nunca se suelta desde un callback. Si falla, no hay nada que hacer.
            let _ = unsafe { self.manager.UnregisterSessionNotification(callback) };
        }
    }
}

/// Todas las sesiones de apps en todas las salidas activas (sin avisos).
/// Si un dispositivo falla (p. ej. se desconectó a mitad), se salta.
pub fn enumerate<'com>(devices: &DeviceEnumerator<'com>) -> AudioResult<Vec<AudioSession<'com>>> {
    let mut sessions = Vec::new();
    for hub in devices.session_hubs(None)? {
        if let Ok(list) = hub.sessions() {
            sessions.extend(list);
        }
    }
    Ok(sessions)
}

fn open_session<'com>(
    list: &IAudioSessionEnumerator,
    index: i32,
    device_id: &str,
) -> AudioResult<Option<AudioSession<'com>>> {
    // SAFETY: `list` es un IAudioSessionEnumerator vivo. (Un índice fuera de
    // rango solo daría un error, no comportamiento indefinido.)
    let control = unsafe { list.GetSession(index) }.ctx("GetSession")?;
    let control: IAudioSessionControl2 = control.cast().ctx("QI IAudioSessionControl2")?;

    // SAFETY: `control` es válido. Devuelve S_OK solo para "Sonidos del sistema".
    if unsafe { control.IsSystemSoundsSession() } == S_OK {
        return Ok(None);
    }
    // SAFETY: `control` es válido.
    if unsafe { control.GetState() }.ctx("GetState")? == AudioSessionStateExpired {
        return Ok(None);
    }
    // SAFETY: `control` es válido.
    let pid = unsafe { control.GetProcessId() }.ctx("GetProcessId")?;
    if pid == 0 {
        return Ok(None);
    }
    // SAFETY: `control` es válido; la cadena devuelta es de CoTaskMemAlloc.
    let raw_id =
        unsafe { control.GetSessionInstanceIdentifier() }.ctx("GetSessionInstanceIdentifier")?;
    // SAFETY: ver arriba: la cadena pasa a ser nuestra y se libera al soltarla.
    let instance_id = unsafe { CoTaskMemString::from_raw(raw_id) }.to_string_lossy();

    Ok(Some(AudioSession {
        pid,
        exe: exe_name(pid),
        device_id: device_id.to_owned(),
        instance_id,
        volume: control.cast().ctx("QI ISimpleAudioVolume")?,
        meter: control.cast().ctx("QI IAudioMeterInformation")?,
        control,
        _com: PhantomData,
    }))
}
