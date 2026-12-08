//! Iniciar con Windows: el valor "Mixer" en la clave Run **del usuario**
//! (HKCU). Nunca se escribe en HKLM, aunque Mixer corra como administrador.
//!
//! Windows guarda aparte, en `StartupApproved\Run`, si el usuario desactivó
//! el inicio desde el Administrador de tareas o Configuración. Esa decisión
//! se respeta: al arrancar solo se lee, y se escribe únicamente cuando el
//! usuario cambia la opción en la bandeja.

use crate::{tr, trf};
use windows_registry::CURRENT_USER;

use crate::tray::AUTOSTART_ARG;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const VALUE: &str = "Mixer";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// No hay valor en Run.
    Off,
    /// Registrado y permitido.
    On,
    /// Registrado, pero el usuario lo desactivó en el Administrador de tareas.
    DisabledByUser,
}

/// Comando que Windows ejecuta al iniciar sesión.
fn command() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| format!("No se encontró el ejecutable: {e}"))?;
    Ok(format!("\"{}\" {AUTOSTART_ARG}", exe.display()))
}

fn registered() -> Option<String> {
    CURRENT_USER.open(RUN).ok()?.get_string(VALUE).ok()
}

/// En `StartupApproved` el primer byte impar (0x03, 0x07…) significa
/// desactivado; si no hay valor, está permitido.
fn disabled_by_user() -> bool {
    CURRENT_USER
        .open(APPROVED)
        .and_then(|key| key.get_value(VALUE))
        .is_ok_and(|value| value.first().is_some_and(|b| b & 1 == 1))
}

pub fn status() -> Status {
    match registered() {
        None => Status::Off,
        Some(_) if disabled_by_user() => Status::DisabledByUser,
        Some(_) => Status::On,
    }
}

/// Al arrancar: devuelve si Mixer debe considerarse "Iniciar con Windows",
/// dado lo que pide la config (`wanted`) y lo que dice Windows.
/// - Desactivado por el usuario en Windows: manda Windows (`false`).
/// - Pedido y sin registrar (primera vez) o con otra ruta (Mixer se movió):
///   se escribe Run, sin tocar lo que el usuario decidió en Windows.
/// - Registrado y permitido: `true`, aunque la config dijera otra cosa.
pub fn reconcile(wanted: bool) -> Result<bool, String> {
    match status() {
        Status::DisabledByUser => Ok(false),
        Status::On => {
            let command = command()?;
            if registered().as_deref() != Some(command.as_str()) {
                write_run(&command)?;
            }
            Ok(true)
        }
        Status::Off if wanted => {
            write_run(&command()?)?;
            Ok(true)
        }
        Status::Off => Ok(false),
    }
}

/// El usuario cambió la opción en la bandeja.
pub fn set(enabled: bool) -> Result<(), String> {
    if enabled {
        write_run(&command()?)?;
        // Quitar la marca de "desactivado" que pudo dejar el Administrador de tareas.
        remove_value(APPROVED);
    } else {
        remove_value(RUN);
        remove_value(APPROVED);
        if registered().is_some() {
            return Err(tr!(
                "No se pudo quitar Mixer del inicio de Windows.",
                "Couldn't remove Mixer from Windows startup."
            )
            .into());
        }
    }
    Ok(())
}

fn write_run(command: &str) -> Result<(), String> {
    CURRENT_USER
        .create(RUN)
        .and_then(|key| key.set_string(VALUE, command))
        .map_err(|e| {
            trf!(
                "No se pudo registrar el inicio con Windows: {e}",
                "Couldn't register starting with Windows: {e}"
            )
        })
}

/// Borra el valor "Mixer" de una clave si existe (si no, no hay nada que hacer).
fn remove_value(path: &str) {
    let exists = CURRENT_USER
        .open(path)
        .and_then(|key| key.get_type(VALUE))
        .is_ok();
    if !exists {
        return;
    }
    if let Err(e) = CURRENT_USER
        .create(path)
        .and_then(|key| key.remove_value(VALUE))
    {
        crate::logs::warn(&format!("No se pudo borrar {path}\\{VALUE}: {e}"));
    }
}
