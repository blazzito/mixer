//! Ejecuta el ayudante de "Mejorar voz" como administrador (ventana de
//! permisos de Windows, UAC) y espera a que termine.
//!
//! Es la única excepción aprobada a "nunca pide administrador": solo para
//! instalar, actualizar o quitar el efecto, y siempre porque el usuario lo
//! pidió con un botón. Mixer sigue corriendo como usuario normal.

use std::path::Path;

use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED};
use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows::Win32::UI::Shell::{
    SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{HSTRING, PCWSTR, w};

/// Cómo terminó.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Elevated {
    /// Terminó con este código de salida.
    Exited(u32),
    /// El usuario dijo "No" en la ventana de permisos.
    Cancelled,
}

/// Lanza `exe` con `args` como administrador, sin ventana, y espera.
/// `exe` debe ser una ruta absoluta (nunca se busca en el PATH).
///
/// Bloquea: llamarla fuera del hilo del motor y de la interfaz.
pub fn run(exe: &Path, args: &str) -> Result<Elevated, String> {
    if !exe.is_absolute() {
        return Err("ruta del ayudante no absoluta".into());
    }
    let file = HSTRING::from(exe.as_os_str());
    let params = HSTRING::from(args);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: `info` está completo y sus cadenas (`file`, `params`) viven
    // durante la llamada.
    if let Err(e) = unsafe { ShellExecuteExW(&mut info) } {
        if e.code() == ERROR_CANCELLED.to_hresult() {
            return Ok(Elevated::Cancelled);
        }
        return Err(format!("no se pudo lanzar el ayudante: {e}"));
    }
    if info.hProcess.is_invalid() {
        return Err("el ayudante no devolvió su proceso".into());
    }
    let mut code = 1u32;
    // SAFETY: `hProcess` es el proceso que acabamos de lanzar (lo pedimos con
    // SEE_MASK_NOCLOSEPROCESS); se espera, se lee su código y se cierra una
    // sola vez.
    let read = unsafe {
        WaitForSingleObject(info.hProcess, INFINITE);
        let read = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        read
    };
    read.map_err(|e| format!("no se pudo leer el resultado del ayudante: {e}"))?;
    Ok(Elevated::Exited(code))
}
