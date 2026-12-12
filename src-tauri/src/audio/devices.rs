//! Dispositivos de salida y de entrada (IMMDeviceEnumerator).

use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{ERROR_NOT_FOUND, PROPERTYKEY};
use windows::Win32::Media::Audio::{
    DEVICE_STATE, DEVICE_STATE_ACTIVE, DEVICE_STATE_DISABLED, EDataFlow, ERole, IMMDevice,
    IMMDeviceEnumerator, IMMNotificationClient, MMDeviceEnumerator, PKEY_AudioEndpoint_FormFactor,
    eCapture, eCommunications, eConsole, eRender,
};
use windows::Win32::System::Com::StructuredStorage::{
    PropVariantToStringAlloc, PropVariantToUInt32,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, STGM_READ};
use windows::core::{GUID, HSTRING};

use std::marker::PhantomData;

use super::com::{CoTaskMemString, ComThread};
use super::endpoint::Endpoint;
use super::error::Context;
use super::notify::{DeviceCallback, EventSink};
use super::sessions::DeviceSessions;
use super::{AudioError, AudioResult};

/// Un dispositivo de audio (salida o entrada). También se guarda en la
/// config para seguir mostrándolo cuando se desconecta.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DeviceInfo {
    /// Id del endpoint, p. ej. `{0.0.0.00000000}.{guid}`.
    pub id: String,
    /// Nombre visible, p. ej. "Altavoces (Realtek Audio)".
    pub name: String,
    /// Tipo de salida (para el ícono de la interfaz).
    pub kind: DeviceKind,
    /// El aparato físico, p. ej. `USB\VID_0B05&PID_1B84&MI_00\9&203F…`. El id
    /// del endpoint cambia si Windows lo vuelve a crear (al actualizarse, o
    /// en otro puerto si el aparato no tiene número de serie): con esto se
    /// reconoce que es el mismo. `None` si Windows no lo dice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardware: Option<String>,
}

/// Ruta del aparato que hay detrás del endpoint (`{1}.USB\VID…`). No está en
/// los encabezados de Windows; si falta, solo se pierde el reconocerlo.
const PKEY_HARDWARE_PATH: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xb3f8fa53_0004_438e_9003_51a46e139bfc),
    pid: 2,
};

/// Tipo de dispositivo según el "form factor" que Windows guarda del endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DeviceKind {
    Headphones,
    Speakers,
    /// Pantalla o monitor (HDMI / DisplayPort).
    Display,
    /// Salida digital (S/PDIF, passthrough).
    Digital,
    Microphone,
    Other,
}

impl DeviceKind {
    /// Valores de `EndpointFormFactor` (mmdeviceapi.h).
    fn from_form_factor(value: u32) -> Self {
        match value {
            3 | 5 | 6 => Self::Headphones, // Headphones, Headset, Handset
            1 => Self::Speakers,
            9 => Self::Display,     // DigitalAudioDisplayDevice
            7 | 8 => Self::Digital, // UnknownDigitalPassthrough, SPDIF
            4 => Self::Microphone,
            _ => Self::Other,
        }
    }

    /// En las entradas: auriculares con micrófono o, si no, micrófono (los
    /// de "línea" o tipo desconocido también son micrófonos para el usuario).
    fn input_from_form_factor(value: u32) -> Self {
        match value {
            3 | 5 | 6 => Self::Headphones,
            _ => Self::Microphone,
        }
    }
}

/// Envoltorio de `IMMDeviceEnumerator`. No es `Send`: se usa en el hilo que lo
/// creó, y no puede vivir más que su `ComThread` (tiempo de vida `'com`).
pub struct DeviceEnumerator<'com> {
    inner: IMMDeviceEnumerator,
    _com: PhantomData<&'com ComThread>,
}

impl<'com> DeviceEnumerator<'com> {
    pub fn new(_com: &'com ComThread) -> AudioResult<Self> {
        // SAFETY: COM está inicializado en este hilo (lo prueba `_com`); el CLSID
        // es el de MMDeviceEnumerator y pedimos su interfaz documentada.
        let inner: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
                .ctx("CoCreateInstance(MMDeviceEnumerator)")?;
        Ok(Self {
            inner,
            _com: PhantomData,
        })
    }

    /// Pide a Windows avisos de conexión, desconexión y cambio de
    /// predeterminado. Se dan de baja al soltar el [`DeviceWatch`].
    pub fn watch(&self, sink: EventSink) -> AudioResult<DeviceWatch<'com>> {
        let client: IMMNotificationClient = DeviceCallback::new(sink).into();
        // SAFETY: `inner` está vivo y Windows retiene `client` (AddRef)
        // mientras esté registrado.
        unsafe { self.inner.RegisterEndpointNotificationCallback(&client) }
            .ctx("RegisterEndpointNotificationCallback")?;
        Ok(DeviceWatch {
            enumerator: self.inner.clone(),
            client,
            _com: PhantomData,
        })
    }

    /// Un gestor de sesiones por cada salida activa. Con `sink`, cada uno avisa
    /// cuando aparece una sesión nueva. Las salidas que fallan se saltan.
    pub fn session_hubs(&self, sink: Option<&EventSink>) -> AudioResult<Vec<DeviceSessions<'com>>> {
        Self::hubs(self.active_outputs()?, sink)
    }

    fn hubs(
        devices: Vec<(String, IMMDevice)>,
        sink: Option<&EventSink>,
    ) -> AudioResult<Vec<DeviceSessions<'com>>> {
        Ok(devices
            .into_iter()
            .filter_map(|(id, device)| DeviceSessions::open(id, &device, sink).ok())
            .collect())
    }

    /// Salidas activas (conectadas y habilitadas) con id y nombre.
    pub fn outputs(&self) -> AudioResult<Vec<DeviceInfo>> {
        Self::infos(self.active_outputs()?, DeviceKind::from_form_factor)
    }

    /// Entradas activas (micrófonos) con id y nombre.
    pub fn inputs(&self) -> AudioResult<Vec<DeviceInfo>> {
        Self::infos(self.active(eCapture)?, DeviceKind::input_from_form_factor)
    }

    /// Salidas deshabilitadas en Windows (panel de Sonido o Mixer): no
    /// suenan ni las ve ninguna app hasta habilitarlas de nuevo.
    pub fn disabled_outputs(&self) -> AudioResult<Vec<DeviceInfo>> {
        Self::infos(
            self.by_state(eRender, DEVICE_STATE_DISABLED)?,
            DeviceKind::from_form_factor,
        )
    }

    /// Micrófonos deshabilitados en Windows.
    pub fn disabled_inputs(&self) -> AudioResult<Vec<DeviceInfo>> {
        Self::infos(
            self.by_state(eCapture, DEVICE_STATE_DISABLED)?,
            DeviceKind::input_from_form_factor,
        )
    }

    fn infos(
        devices: Vec<(String, IMMDevice)>,
        kind: fn(u32) -> DeviceKind,
    ) -> AudioResult<Vec<DeviceInfo>> {
        devices
            .into_iter()
            .map(|(id, device)| {
                Ok(DeviceInfo {
                    name: friendly_name(&device).unwrap_or_else(|_| id.clone()),
                    kind: form_factor(&device).map_or(DeviceKind::Other, kind),
                    hardware: hardware_path(&device),
                    id,
                })
            })
            .collect()
    }

    /// Salida predeterminada de Windows (rol consola). `None` si no hay ninguna.
    pub fn default_output_id(&self) -> AudioResult<Option<String>> {
        self.default_id(eRender, eConsole)
    }

    /// Entrada predeterminada de Windows (rol consola). `None` si no hay ninguna.
    pub fn default_input_id(&self) -> AudioResult<Option<String>> {
        self.default_id(eCapture, eConsole)
    }

    /// Entrada predeterminada para comunicaciones (apps de llamadas).
    pub fn default_communications_input_id(&self) -> AudioResult<Option<String>> {
        self.default_id(eCapture, eCommunications)
    }

    fn default_id(&self, flow: EDataFlow, role: ERole) -> AudioResult<Option<String>> {
        // SAFETY: `inner` es un IMMDeviceEnumerator válido; los argumentos son enums válidos.
        match unsafe { self.inner.GetDefaultAudioEndpoint(flow, role) } {
            Ok(device) => device_id(&device).map(Some),
            // E_NOTFOUND (0x80070490): no hay ninguna salida conectada.
            Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => Ok(None),
            Err(e) => Err(e).ctx("GetDefaultAudioEndpoint"),
        }
    }

    /// Pares (id, dispositivo) de las salidas activas. Para uso interno del módulo.
    pub(crate) fn active_outputs(&self) -> AudioResult<Vec<(String, IMMDevice)>> {
        self.active(eRender)
    }

    /// Abre un dispositivo por su id para leer y cambiar su volumen, nivel,
    /// etc. Falla si el id no existe (p. ej. se desconectó).
    pub fn endpoint(&self, id: &str) -> AudioResult<Endpoint<'com>> {
        let wide = HSTRING::from(id);
        // SAFETY: `inner` es válido y `wide` es una cadena terminada en NUL
        // que vive más que la llamada (la API no se queda con ella).
        let device = unsafe { self.inner.GetDevice(&wide) }.ctx("GetDevice")?;
        Ok(Endpoint::new(id.to_owned(), device))
    }

    fn active(&self, flow: EDataFlow) -> AudioResult<Vec<(String, IMMDevice)>> {
        self.by_state(flow, DEVICE_STATE_ACTIVE)
    }

    fn by_state(
        &self,
        flow: EDataFlow,
        state: DEVICE_STATE,
    ) -> AudioResult<Vec<(String, IMMDevice)>> {
        // SAFETY: `inner` es válido; el flujo y el estado son valores documentados.
        let collection =
            unsafe { self.inner.EnumAudioEndpoints(flow, state) }.ctx("EnumAudioEndpoints")?;
        // SAFETY: `collection` es un IMMDeviceCollection válido.
        let count = unsafe { collection.GetCount() }.ctx("IMMDeviceCollection::GetCount")?;

        let mut out = Vec::with_capacity(count as usize);
        for i in 0..count {
            // SAFETY: `i < count`, índice válido de la colección.
            let device = unsafe { collection.Item(i) }.ctx("IMMDeviceCollection::Item")?;
            out.push((device_id(&device)?, device));
        }
        Ok(out)
    }
}

/// Registro de avisos de dispositivos; al soltarlo se da de baja.
pub struct DeviceWatch<'com> {
    enumerator: IMMDeviceEnumerator,
    client: IMMNotificationClient,
    _com: PhantomData<&'com ComThread>,
}

impl Drop for DeviceWatch<'_> {
    fn drop(&mut self) {
        // SAFETY: `client` se registró en este mismo enumerador en `watch` y
        // nunca se suelta desde un callback. Si falla, no hay nada que hacer.
        let _ = unsafe {
            self.enumerator
                .UnregisterEndpointNotificationCallback(&self.client)
        };
    }
}

/// Id del endpoint. La cadena la reserva Windows y se libera con `CoTaskMemString`.
pub(crate) fn device_id(device: &IMMDevice) -> AudioResult<String> {
    // SAFETY: `device` es un IMMDevice válido.
    let raw = unsafe { device.GetId() }.ctx("IMMDevice::GetId")?;
    // SAFETY: GetId devuelve una cadena reservada con CoTaskMemAlloc que pasa a ser nuestra.
    let id = unsafe { CoTaskMemString::from_raw(raw) };
    let id = id.to_string_lossy();
    if id.is_empty() {
        return Err(AudioError::InvalidDeviceId(id));
    }
    Ok(id)
}

fn form_factor(device: &IMMDevice) -> AudioResult<u32> {
    // SAFETY: `device` es válido; STGM_READ es acceso de solo lectura.
    let store = unsafe { device.OpenPropertyStore(STGM_READ) }.ctx("OpenPropertyStore")?;
    // SAFETY: `store` es válido y la clave es una constante de Windows.
    // El PROPVARIANT devuelto se libera solo (Drop llama a PropVariantClear).
    let value = unsafe { store.GetValue(&PKEY_AudioEndpoint_FormFactor) }
        .ctx("IPropertyStore::GetValue(FormFactor)")?;
    // SAFETY: `value` es un PROPVARIANT inicializado; solo se lee.
    unsafe { PropVariantToUInt32(&value) }.ctx("PropVariantToUInt32")
}

fn friendly_name(device: &IMMDevice) -> AudioResult<String> {
    text_property(device, &PKEY_Device_FriendlyName)
}

/// `{1}.USB\VID_…` sin el prefijo y en mayúsculas.
fn hardware_path(device: &IMMDevice) -> Option<String> {
    let raw = text_property(device, &PKEY_HARDWARE_PATH).ok()?;
    let path = raw.split_once('.').map_or(raw.as_str(), |(_, rest)| rest);
    (!path.is_empty()).then(|| path.to_uppercase())
}

fn text_property(device: &IMMDevice, key: &PROPERTYKEY) -> AudioResult<String> {
    // SAFETY: `device` es válido; STGM_READ es acceso de solo lectura.
    let store = unsafe { device.OpenPropertyStore(STGM_READ) }.ctx("OpenPropertyStore")?;
    // SAFETY: `store` es válido y `key` vive durante la llamada.
    // El PROPVARIANT devuelto se libera solo (Drop llama a PropVariantClear).
    let value = unsafe { store.GetValue(key) }.ctx("IPropertyStore::GetValue")?;
    // SAFETY: `value` es un PROPVARIANT inicializado; la cadena resultante se
    // reserva con CoTaskMemAlloc y pasa a `CoTaskMemString`.
    let text = unsafe { PropVariantToStringAlloc(&value) }.ctx("PropVariantToStringAlloc")?;
    // SAFETY: ver arriba: cadena de CoTaskMemAlloc que ahora es nuestra.
    Ok(unsafe { CoTaskMemString::from_raw(text) }.to_string_lossy())
}
