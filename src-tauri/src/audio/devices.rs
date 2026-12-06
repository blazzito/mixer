//! Dispositivos de salida (IMMDeviceEnumerator).

use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::ERROR_NOT_FOUND;
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, STGM_READ};

use std::marker::PhantomData;

use super::com::{CoTaskMemString, ComThread};
use super::error::Context;
use super::{AudioError, AudioResult};

/// Una salida de audio activa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    /// Id del endpoint, p. ej. `{0.0.0.00000000}.{guid}`.
    pub id: String,
    /// Nombre visible, p. ej. "Altavoces (Realtek Audio)".
    pub name: String,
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

    /// Salidas activas (conectadas y habilitadas) con id y nombre.
    pub fn outputs(&self) -> AudioResult<Vec<DeviceInfo>> {
        self.active_outputs()?
            .into_iter()
            .map(|(id, device)| {
                Ok(DeviceInfo {
                    name: friendly_name(&device).unwrap_or_else(|_| id.clone()),
                    id,
                })
            })
            .collect()
    }

    /// Salida predeterminada de Windows (rol consola). `None` si no hay ninguna.
    pub fn default_output_id(&self) -> AudioResult<Option<String>> {
        // SAFETY: `inner` es un IMMDeviceEnumerator válido; los argumentos son enums válidos.
        match unsafe { self.inner.GetDefaultAudioEndpoint(eRender, eConsole) } {
            Ok(device) => device_id(&device).map(Some),
            // E_NOTFOUND (0x80070490): no hay ninguna salida conectada.
            Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => Ok(None),
            Err(e) => Err(e).ctx("GetDefaultAudioEndpoint"),
        }
    }

    /// Pares (id, dispositivo) de las salidas activas. Para uso interno del módulo.
    pub(crate) fn active_outputs(&self) -> AudioResult<Vec<(String, IMMDevice)>> {
        // SAFETY: `inner` es válido; eRender + DEVICE_STATE_ACTIVE son valores documentados.
        let collection = unsafe { self.inner.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }
            .ctx("EnumAudioEndpoints")?;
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

fn friendly_name(device: &IMMDevice) -> AudioResult<String> {
    // SAFETY: `device` es válido; STGM_READ es acceso de solo lectura.
    let store = unsafe { device.OpenPropertyStore(STGM_READ) }.ctx("OpenPropertyStore")?;
    // SAFETY: `store` es válido y la clave es una constante de Windows.
    // El PROPVARIANT devuelto se libera solo (Drop llama a PropVariantClear).
    let value = unsafe { store.GetValue(&PKEY_Device_FriendlyName) }
        .ctx("IPropertyStore::GetValue(FriendlyName)")?;
    // SAFETY: `value` es un PROPVARIANT inicializado; la cadena resultante se
    // reserva con CoTaskMemAlloc y pasa a `CoTaskMemString`.
    let text = unsafe { PropVariantToStringAlloc(&value) }.ctx("PropVariantToStringAlloc")?;
    // SAFETY: ver arriba: cadena de CoTaskMemAlloc que ahora es nuestra.
    Ok(unsafe { CoTaskMemString::from_raw(text) }.to_string_lossy())
}
