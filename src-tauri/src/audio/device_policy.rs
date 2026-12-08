//! Micrófono predeterminado, "Escuchar este dispositivo" y habilitar o
//! deshabilitar dispositivos con `IPolicyConfig` (no documentada), y la
//! propiedad de "Escuchar" (tampoco documentada).
//!
//! Es una interfaz NO documentada de Windows: la que usa el panel de Sonido
//! (mmsys.cpl) para "Establecer como predeterminado" y para guardar las
//! propiedades de un dispositivo. Escribir esas propiedades directamente pide
//! permisos de administrador; a través de esta interfaz lo hace el servicio de
//! audio de Windows, como usuario normal. Todo su uso está aislado aquí.
//!
//! ## De dónde salen el IID, el CLSID y el orden de métodos
//!
//! - `PolicyConfig.h` de Sunshine (LizardByte), documentado en
//!   docs.lizardbyte.dev/projects/sunshine/v2025.118.151840/PolicyConfig_8h_source.html:
//!   IID `f8679f50-850a-41cf-9c72-430f290290c8`, CLSID de `CPolicyConfigClient`
//!   `870af99c-171d-4f9e-af0d-e63df40c2bc9`, hereda de IUnknown y declara en
//!   este orden: GetMixFormat, GetDeviceFormat, ResetDeviceFormat,
//!   SetDeviceFormat, GetProcessingPeriod, SetProcessingPeriod, GetShareMode,
//!   SetShareMode, GetPropertyValue, SetPropertyValue, SetDefaultEndpoint,
//!   SetEndpointVisibility.
//! - Ese encabezado declara Get/SetPropertyValue sin el parámetro `bFxStore`,
//!   pero en Windows 11 (26300) eso falla: SetPropertyValue devuelve
//!   0x800706C5 y GetPropertyValue no devuelve nada. Con `bFxStore` (un BOOL
//!   tras el id; FALSE = propiedades del dispositivo, no de sus efectos) las
//!   dos funcionan: GetPropertyValue devolvió el nombre correcto de cada
//!   micrófono y SetPropertyValue activó y desactivó "Escuchar". Por eso aquí
//!   se declaran con `bFxStore`. SetDefaultEndpoint no depende de eso: su
//!   posición en la vtable es la misma en las dos variantes, igual que la de
//!   SetEndpointVisibility (la que usa "Deshabilitar" en el panel de Sonido;
//!   `bVisible` es un INT: 0 deshabilita, 1 habilita).
//!
//! Si Windows no entrega esta interfaz, [`DevicePolicy::new`] falla y la app
//! sigue sin poder cambiar el micrófono ni "Escuchar" (el resto funciona).
//!
//! ## La propiedad de "Escuchar este dispositivo"
//!
//! No está en los encabezados de Windows. Es la que guarda la casilla de la
//! pestaña Escuchar (mmsys.cpl > Grabar > Propiedades). Se comprobó en
//! Windows 11 (26300) leyendo el almacén de propiedades de cada micrófono
//! antes y después de marcar la casilla a mano: solo cambió
//! `{24dbb0fc-9311-4b3d-9cf0-18ff155639d4},1`, de falso a VT_BOOL verdadero
//! (en un micrófono donde nunca se tocó, la propiedad no existe = apagado).

#![allow(non_snake_case)]

use std::marker::PhantomData;

use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{ERole, eCommunications, eConsole, eMultimedia};
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantToBoolean};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, STGM_READ};
use windows::Win32::System::Variant::VT_EMPTY;
use windows::core::{BOOL, GUID, HRESULT, HSTRING, IUnknown, IUnknown_Vtbl, PCWSTR, interface};

use super::com::ComThread;
use super::endpoint::Endpoint;
use super::error::Context;
use super::{AudioError, AudioResult};

/// Grupo de propiedades de "Escuchar este dispositivo" (ver arriba).
pub(crate) const LISTEN_FMTID: GUID = GUID::from_u128(0x24dbb0fc_9311_4b3d_9cf0_18ff155639d4);
/// Casilla "Escuchar este dispositivo" (VT_BOOL).
const PKEY_LISTEN_ENABLED: PROPERTYKEY = PROPERTYKEY {
    fmtid: LISTEN_FMTID,
    pid: 1,
};

const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// Posiciones: 0-2 IUnknown, 3-10 los 8 métodos sin usar, 11 GetPropertyValue,
/// 12 SetPropertyValue, 13 SetDefaultEndpoint, 14 SetEndpointVisibility. Los métodos sin usar nunca se
/// llaman: solo ocupan su lugar para que los demás caigan donde deben.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    unsafe fn GetMixFormat(&self) -> HRESULT;
    unsafe fn GetDeviceFormat(&self) -> HRESULT;
    unsafe fn ResetDeviceFormat(&self) -> HRESULT;
    unsafe fn SetDeviceFormat(&self) -> HRESULT;
    unsafe fn GetProcessingPeriod(&self) -> HRESULT;
    unsafe fn SetProcessingPeriod(&self) -> HRESULT;
    unsafe fn GetShareMode(&self) -> HRESULT;
    unsafe fn SetShareMode(&self) -> HRESULT;
    /// No se usa; se declara con la firma verificada (ver arriba).
    unsafe fn GetPropertyValue(
        &self,
        device_id: PCWSTR,
        fx_store: BOOL,
        key: *const PROPERTYKEY,
        value: *mut PROPVARIANT,
    ) -> HRESULT;
    /// `value` solo se lee durante la llamada.
    unsafe fn SetPropertyValue(
        &self,
        device_id: PCWSTR,
        fx_store: BOOL,
        key: *const PROPERTYKEY,
        value: *const PROPVARIANT,
    ) -> HRESULT;
    unsafe fn SetDefaultEndpoint(&self, device_id: PCWSTR, role: ERole) -> HRESULT;
    unsafe fn SetEndpointVisibility(&self, device_id: PCWSTR, visible: i32) -> HRESULT;
}

/// Acceso seguro a `IPolicyConfig`. No es `Send`.
pub struct DevicePolicy<'com> {
    inner: IPolicyConfig,
    _com: PhantomData<&'com ComThread>,
}

impl<'com> DevicePolicy<'com> {
    pub fn new(_com: &'com ComThread) -> AudioResult<Self> {
        // SAFETY: COM está inicializado en este hilo (`_com`). CoCreateInstance
        // hace QueryInterface con el IID de nuestra definición; si Windows no lo
        // reconoce devuelve E_NOINTERFACE y no obtenemos una vtable equivocada.
        // Suposición explícita (interfaz no documentada): el orden de métodos
        // no cambia mientras no cambie el IID; las fuentes están arriba.
        let inner: IPolicyConfig =
            unsafe { CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL) }
                .ctx("CoCreateInstance(PolicyConfigClient)")?;
        Ok(Self {
            inner,
            _com: PhantomData,
        })
    }

    /// Hace de `device_id` el dispositivo predeterminado de Windows (en su
    /// sentido: salida o entrada). Con `communications`, también el de
    /// comunicaciones (el que usan las apps de llamadas).
    pub fn set_default(&self, device_id: &str, communications: bool) -> AudioResult<()> {
        let id = checked_id(device_id)?;
        let roles: &[ERole] = if communications {
            &[eConsole, eMultimedia, eCommunications]
        } else {
            &[eConsole, eMultimedia]
        };
        for &role in roles {
            // SAFETY: `inner` está vivo; `id` es una cadena terminada en NUL
            // que vive más que la llamada (la API no se queda con ella).
            unsafe { self.inner.SetDefaultEndpoint(PCWSTR(id.as_ptr()), role) }
                .ok()
                .ctx("IPolicyConfig::SetDefaultEndpoint")?;
        }
        Ok(())
    }

    /// Habilita o deshabilita un dispositivo en Windows, como "Deshabilitar"
    /// del panel de Sonido: deshabilitado no suena ni lo ve ninguna app.
    pub fn set_enabled(&self, device_id: &str, enabled: bool) -> AudioResult<()> {
        let id = checked_id(device_id)?;
        // SAFETY: `inner` está vivo; `id` es una cadena terminada en NUL que
        // vive más que la llamada (la API no se queda con ella).
        unsafe {
            self.inner
                .SetEndpointVisibility(PCWSTR(id.as_ptr()), i32::from(enabled))
        }
        .ok()
        .ctx("IPolicyConfig::SetEndpointVisibility")
    }

    /// Activa o desactiva "Escuchar este dispositivo" de una entrada (suena
    /// por la salida que tenga elegida, la predeterminada si no se cambió).
    pub fn set_listen(&self, device_id: &str, enabled: bool) -> AudioResult<()> {
        let id = checked_id(device_id)?;
        let value = PROPVARIANT::from(enabled);
        // SAFETY: `inner` está vivo; `id`, la clave y `value` viven más que la
        // llamada y la API solo los lee. `value` se libera solo al soltarse.
        unsafe {
            self.inner.SetPropertyValue(
                PCWSTR(id.as_ptr()),
                BOOL::from(false),
                &PKEY_LISTEN_ENABLED,
                &value,
            )
        }
        .ok()
        .ctx("IPolicyConfig::SetPropertyValue(Listen)")
    }
}

/// Un id de endpoint vacío o con NUL dentro no llega a Windows.
fn checked_id(device_id: &str) -> AudioResult<HSTRING> {
    if device_id.is_empty() || device_id.contains('\0') {
        return Err(AudioError::InvalidDeviceId(device_id.to_owned()));
    }
    Ok(HSTRING::from(device_id))
}

/// ¿Está activado "Escuchar este dispositivo" en esta entrada?
pub fn listen(endpoint: &Endpoint<'_>) -> AudioResult<bool> {
    // SAFETY: el dispositivo es válido; STGM_READ es acceso de solo lectura.
    let store =
        unsafe { endpoint.device().OpenPropertyStore(STGM_READ) }.ctx("OpenPropertyStore")?;
    // SAFETY: `store` es válido y la clave es una constante válida. El
    // PROPVARIANT devuelto se libera solo (Drop llama a PropVariantClear).
    let value =
        unsafe { store.GetValue(&PKEY_LISTEN_ENABLED) }.ctx("IPropertyStore::GetValue(Listen)")?;
    // Nunca se tocó la casilla: la propiedad no existe (= apagado).
    if value.vt() == VT_EMPTY {
        return Ok(false);
    }
    // SAFETY: `value` es un PROPVARIANT inicializado; solo se lee.
    Ok(unsafe { PropVariantToBoolean(&value) }
        .ctx("PropVariantToBoolean")?
        .as_bool())
}
