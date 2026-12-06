//! Salida de audio por aplicación con `IAudioPolicyConfigFactory`.
//!
//! Es una interfaz NO documentada de Windows: la misma que usa el "Mezclador de
//! volumen" de Configuración para elegir la salida de cada app. Todo su uso
//! está aislado en este archivo.
//!
//! ## De dónde salen el IID y el orden de métodos
//!
//! - EarTrumpet, commit 00aaa164e9a2c7c3dffbabe7c6dfc2d286f23c39:
//!   `EarTrumpet/Interop/MMDeviceAPI/IAudioPolicyConfigFactoryVariantFor21H2.cs`
//!   y `EarTrumpet/DataModel/WindowsAudio/Internal/AudioPolicyConfigService.cs`.
//! - Earmark (github.com/hoobio/earmark), commit 77900875918bd2233acf54eee40168c1827ffa80:
//!   `src/Earmark.Audio/Interop/IAudioPolicyConfigFactory.cs` (variante "Win11")
//!   y `src/Earmark.Audio/Services/AudioPolicyService.cs`.
//!
//! Las dos fuentes coinciden para Windows 11 (y Windows 10 21H2+):
//! IID `ab3d4648-e242-459f-b02f-541c70306324`, hereda de IInspectable, 19
//! métodos que no usamos y luego Set / Get / ClearAll. La variante anterior de
//! Windows 10 (IID 2a59116d-…) no se soporta: las fuentes no coinciden en su
//! número de métodos y no hay forma de probarla. Si Windows no entrega esta
//! interfaz, [`AudioPolicy::new`] devuelve `PolicyUnavailable` y la app sigue
//! funcionando solo con volúmenes.

#![allow(non_snake_case)]

use std::ffi::c_void;
use std::marker::PhantomData;
use std::ptr;

use windows::Win32::Media::Audio::{EDataFlow, ERole, eConsole, eMultimedia, eRender};
use windows::Win32::System::WinRT::RoGetActivationFactory;
use windows::core::{GUID, HRESULT, HSTRING, IUnknown, IUnknown_Vtbl, h, interface};

use super::com::ComThread;
use super::error::Context;
use super::{AudioError, AudioResult};

/// Clase WinRT que expone la fábrica.
const CLASS_NAME: &HSTRING = h!("Windows.Media.Internal.AudioPolicyConfig");

/// Prefijo y sufijo que convierten un id de endpoint (`{0.0.0.00000000}.{guid}`)
/// en el id de interfaz de dispositivo que espera la API.
const MMDEVAPI_TOKEN: &str = r"\\?\SWD#MMDEVAPI#";
const DEVINTERFACE_AUDIO_RENDER: &str = "#{e6327cad-dcec-4949-ae8a-991e976a79d2}";

/// Definición de la vtable. Posiciones: 0-2 IUnknown, 3-5 IInspectable,
/// 6-24 los 19 métodos sin usar, 25 Set, 26 Get, 27 ClearAll.
///
/// La macro `#[interface]` de windows-rs 0.62 no admite IInspectable como base,
/// así que (igual que Earmark) se hereda de IUnknown y se declaran a mano los
/// tres métodos de IInspectable: la vtable resultante es idéntica.
/// Los nombres de los métodos sin usar son los de EarTrumpet; nunca se llaman,
/// solo ocupan su lugar para que Set/Get caigan en la posición correcta.
#[interface("ab3d4648-e242-459f-b02f-541c70306324")]
unsafe trait IAudioPolicyConfigFactory: IUnknown {
    // --- IInspectable (posiciones 3-5) ---
    unsafe fn GetIids(&self, iid_count: *mut u32, iids: *mut *mut GUID) -> HRESULT;
    unsafe fn GetRuntimeClassName(&self, class_name: *mut *mut c_void) -> HRESULT;
    unsafe fn GetTrustLevel(&self, trust_level: *mut i32) -> HRESULT;
    // --- Métodos sin usar (posiciones 6-24) ---
    unsafe fn add_CtxVolumeChange(&self) -> HRESULT;
    unsafe fn remove_CtxVolumeChanged(&self) -> HRESULT;
    unsafe fn add_RingerVibrateStateChanged(&self) -> HRESULT;
    unsafe fn remove_RingerVibrateStateChange(&self) -> HRESULT;
    unsafe fn SetVolumeGroupGainForId(&self) -> HRESULT;
    unsafe fn GetVolumeGroupGainForId(&self) -> HRESULT;
    unsafe fn GetActiveVolumeGroupForEndpointId(&self) -> HRESULT;
    unsafe fn GetVolumeGroupsForEndpoint(&self) -> HRESULT;
    unsafe fn GetCurrentVolumeContext(&self) -> HRESULT;
    unsafe fn SetVolumeGroupMuteForId(&self) -> HRESULT;
    unsafe fn GetVolumeGroupMuteForId(&self) -> HRESULT;
    unsafe fn SetRingerVibrateState(&self) -> HRESULT;
    unsafe fn GetRingerVibrateState(&self) -> HRESULT;
    unsafe fn SetPreferredChatApplication(&self) -> HRESULT;
    unsafe fn ResetPreferredChatApplication(&self) -> HRESULT;
    unsafe fn GetPreferredChatApplication(&self) -> HRESULT;
    unsafe fn GetCurrentChatApplications(&self) -> HRESULT;
    unsafe fn add_ChatContextChanged(&self) -> HRESULT;
    unsafe fn remove_ChatContextChanged(&self) -> HRESULT;
    /// `device_id` es un HSTRING prestado (la API no se queda con él); nulo = predeterminado.
    unsafe fn SetPersistedDefaultAudioEndpoint(
        &self,
        process_id: u32,
        flow: EDataFlow,
        role: ERole,
        device_id: *mut c_void,
    ) -> HRESULT;
    /// Devuelve en `device_id` un HSTRING nuevo que pasa a ser nuestro.
    unsafe fn GetPersistedDefaultAudioEndpoint(
        &self,
        process_id: u32,
        flow: EDataFlow,
        role: ERole,
        device_id: *mut *mut c_void,
    ) -> HRESULT;
    unsafe fn ClearAllPersistedApplicationDefaultEndpoints(&self) -> HRESULT;
}

/// Roles que se fijan para cada app (los mismos que usa EarTrumpet).
const ROLES: [ERole; 2] = [eConsole, eMultimedia];

/// Acceso seguro a la salida por aplicación. No es `Send`.
pub struct AudioPolicy<'com> {
    factory: IAudioPolicyConfigFactory,
    _com: PhantomData<&'com ComThread>,
}

impl<'com> AudioPolicy<'com> {
    /// Obtiene la fábrica. Si Windows no la ofrece con el IID esperado devuelve
    /// [`AudioError::PolicyUnavailable`].
    pub fn new(_com: &'com ComThread) -> AudioResult<Self> {
        // SAFETY: COM está inicializado en este hilo (`_com`). `CLASS_NAME` es un
        // HSTRING estático válido. RoGetActivationFactory hace QueryInterface con
        // el IID de nuestra definición; si Windows no lo reconoce devuelve
        // E_NOINTERFACE y no obtenemos un puntero con una vtable equivocada.
        // Suposición explícita (interfaz no documentada): Microsoft cambia el
        // IID cuando cambia la disposición de la vtable, como hizo en 21H2. Si
        // algún día cambiara los métodos sin cambiar el IID, esta llamada no
        // lo detectaría; por eso la definición cita sus fuentes arriba.
        let factory = unsafe { RoGetActivationFactory::<IAudioPolicyConfigFactory>(CLASS_NAME) }
            .map_err(|e| AudioError::PolicyUnavailable {
                code: e.code().0,
                message: e.message(),
            })?;
        Ok(Self {
            factory,
            _com: PhantomData,
        })
    }

    /// Hace que el proceso `pid` suene por `endpoint_id`, o por el predeterminado
    /// de Windows si es `None`. Windows lo recuerda para ese ejecutable.
    pub fn set_app_output(&self, pid: u32, endpoint_id: Option<&str>) -> AudioResult<()> {
        // El HSTRING vive hasta el final de la función, más que las llamadas
        // que lo toman prestado; al soltarse windows-rs libera su referencia.
        let device = endpoint_id
            .map(persisted_id)
            .transpose()?
            .map(HSTRING::from);
        let raw: *mut c_void = match &device {
            // SAFETY: HSTRING es #[repr(transparent)] sobre un puntero al
            // encabezado de la cadena: copiar sus bits da el handle HSTRING
            // del ABI sin transferir la propiedad (no se libera dos veces).
            Some(h) => unsafe { std::mem::transmute_copy::<HSTRING, *mut c_void>(h) },
            None => ptr::null_mut(),
        };
        // Si un rol se aplica y el siguiente falla, se intenta dejar el primero
        // como estaba para no dejar la app con roles mezclados.
        for (done, role) in ROLES.into_iter().enumerate() {
            // SAFETY: `factory` es válida (IID verificado por QueryInterface);
            // `raw` es nulo o un HSTRING vivo hasta el final de la función.
            let hr = unsafe {
                self.factory
                    .SetPersistedDefaultAudioEndpoint(pid, eRender, role, raw)
            };
            if let Err(err) = hr.ok().ctx("SetPersistedDefaultAudioEndpoint") {
                for &applied in ROLES.get(..done).unwrap_or(&[]) {
                    // SAFETY: igual que arriba; puntero nulo = volver al predeterminado.
                    // Es un intento de limpieza: si también falla no hay más que hacer.
                    let _ = unsafe {
                        self.factory.SetPersistedDefaultAudioEndpoint(
                            pid,
                            eRender,
                            applied,
                            ptr::null_mut(),
                        )
                    };
                }
                return Err(err);
            }
        }
        Ok(())
    }

    /// Salida fijada para `pid` (id de endpoint), o `None` si usa el predeterminado.
    pub fn app_output(&self, pid: u32) -> AudioResult<Option<String>> {
        let mut raw: *mut c_void = ptr::null_mut();
        // SAFETY: `factory` es válida y `raw` es un puntero escribible.
        let hr = unsafe {
            self.factory
                .GetPersistedDefaultAudioEndpoint(pid, eRender, eMultimedia, &mut raw)
        };
        // SAFETY: en cualquier caso `raw` es nulo o un HSTRING que la API nos
        // entregó en propiedad; envolverlo en HSTRING garantiza que se libere
        // también en el camino de error (HSTRING nulo = cadena vacía, sin liberar).
        let value: HSTRING = unsafe { std::mem::transmute::<*mut c_void, HSTRING>(raw) };
        hr.ok().ctx("GetPersistedDefaultAudioEndpoint")?;
        Ok(unpack_id(&value.to_string_lossy()))
    }

    /// Borra la salida fijada de *todas* las apps: todas vuelven a usar el
    /// predeterminado de Windows ("Restablecer audio de Windows").
    pub fn clear_all(&self) -> AudioResult<()> {
        // SAFETY: `factory` es válida (IID verificado por QueryInterface) y el
        // método no recibe argumentos.
        unsafe { self.factory.ClearAllPersistedApplicationDefaultEndpoints() }
            .ok()
            .ctx("ClearAllPersistedApplicationDefaultEndpoints")
    }
}

/// `{0.0.0.00000000}.{guid}` -> `\\?\SWD#MMDEVAPI#{0.0.0.00000000}.{guid}#{e6327cad-…}`.
fn persisted_id(endpoint_id: &str) -> AudioResult<String> {
    let valid = !endpoint_id.is_empty()
        && endpoint_id.len() <= 128
        && endpoint_id
            .chars()
            .all(|c| c.is_ascii_hexdigit() || matches!(c, '{' | '}' | '.' | '-'));
    if !valid {
        return Err(AudioError::InvalidDeviceId(endpoint_id.to_owned()));
    }
    Ok(format!(
        "{MMDEVAPI_TOKEN}{endpoint_id}{DEVINTERFACE_AUDIO_RENDER}"
    ))
}

/// Inverso de [`persisted_id`]; `None` si está vacío (predeterminado).
fn unpack_id(value: &str) -> Option<String> {
    let id = value.strip_prefix(MMDEVAPI_TOKEN).unwrap_or(value);
    let id = id.strip_suffix(DEVINTERFACE_AUDIO_RENDER).unwrap_or(id);
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "{0.0.0.00000000}.{8c3a1b2e-1234-4abc-9def-0123456789ab}";

    #[test]
    fn arma_el_id_completo() {
        assert_eq!(
            persisted_id(ID).unwrap(),
            r"\\?\SWD#MMDEVAPI#{0.0.0.00000000}.{8c3a1b2e-1234-4abc-9def-0123456789ab}#{e6327cad-dcec-4949-ae8a-991e976a79d2}"
        );
    }

    #[test]
    fn ida_y_vuelta() {
        assert_eq!(unpack_id(&persisted_id(ID).unwrap()).as_deref(), Some(ID));
        assert_eq!(unpack_id(""), None);
    }

    #[test]
    fn rechaza_ids_raros() {
        for bad in ["", "abc#def", r"..\x", "{0.0.0.0}\0", &"a".repeat(200)] {
            assert!(persisted_id(bad).is_err(), "{bad:?} debería rechazarse");
        }
    }
}
