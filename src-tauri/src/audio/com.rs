//! Inicialización de COM por hilo y cadenas reservadas por Windows.

use std::ffi::c_void;
use std::marker::PhantomData;

use windows::Win32::System::Com::{
    COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::core::PWSTR;

use super::AudioResult;
use super::error::Context;

/// Prueba de que COM está inicializado en el hilo actual (apartamento MTA).
///
/// No es `Send` ni `Sync`: vive y muere en el hilo que lo creó, y al soltarse
/// llama a `CoUninitialize`. Los envoltorios COM del módulo (`DeviceEnumerator`,
/// `AudioSession`, `AudioPolicy`) se crean con un `&'com ComThread` y guardan
/// ese tiempo de vida: el compilador impide soltar `ComThread` mientras alguno
/// siga vivo, así ningún `Release` llega después de `CoUninitialize`.
///
/// Esto no compila (el enumerador sobreviviría a COM):
/// ```compile_fail,E0597
/// use mixer_lib::audio::{ComThread, devices::DeviceEnumerator};
/// fn f() -> Result<(), mixer_lib::audio::AudioError> {
///     let _devices = {
///         let com = ComThread::init()?;
///         DeviceEnumerator::new(&com)?
///     };
///     Ok(())
/// }
/// ```
pub struct ComThread {
    _not_send: PhantomData<*const ()>,
}

impl ComThread {
    /// Llama a `CoInitializeEx(COINIT_MULTITHREADED)` en este hilo.
    pub fn init() -> AudioResult<Self> {
        // SAFETY: `pvreserved` debe ser nulo (None). Si devuelve éxito (S_OK o
        // S_FALSE) queda equilibrado con el `CoUninitialize` de `Drop`; si falla
        // no se construye `ComThread` y no se llama a `CoUninitialize`.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .ctx("CoInitializeEx")?;
        Ok(Self {
            _not_send: PhantomData,
        })
    }
}

impl Drop for ComThread {
    fn drop(&mut self) {
        // SAFETY: solo existe un `ComThread` si `CoInitializeEx` tuvo éxito en
        // este mismo hilo (no es `Send`), así que la llamada está equilibrada.
        // Los envoltorios COM públicos toman prestado `self` con el tiempo de
        // vida 'com, así que ya se soltaron todos (con su Release) antes de
        // llegar aquí. Los objetos COM crudos (`pub(crate)`) no salen del módulo
        // sin estar dentro de uno de esos envoltorios.
        unsafe { CoUninitialize() };
    }
}

/// Cadena `PWSTR` reservada por Windows con `CoTaskMemAlloc`; se libera al soltarla.
pub(crate) struct CoTaskMemString(PWSTR);

impl CoTaskMemString {
    /// Toma posesión de una cadena devuelta por una API COM.
    ///
    /// # Safety
    /// `ptr` debe ser nulo o haber sido reservado con `CoTaskMemAlloc`, terminar
    /// en NUL y no liberarse en ningún otro sitio.
    pub(crate) unsafe fn from_raw(ptr: PWSTR) -> Self {
        Self(ptr)
    }

    pub(crate) fn to_string_lossy(&self) -> String {
        if self.0.is_null() {
            return String::new();
        }
        // SAFETY: según el contrato de `from_raw`, el puntero no es nulo, apunta
        // a una cadena terminada en NUL y sigue viva mientras exista `self`.
        String::from_utf16_lossy(unsafe { self.0.as_wide() })
    }
}

impl Drop for CoTaskMemString {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: el puntero vino de `CoTaskMemAlloc` (contrato de `from_raw`)
            // y solo se libera aquí, una vez.
            unsafe { CoTaskMemFree(Some(self.0.0 as *const c_void)) };
        }
    }
}
