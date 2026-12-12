//! Icono siempre visible junto al reloj, en vez de dentro de la flecha `^`.
//!
//! Windows 11 guarda esa decisión por icono en `NotifyIconSettings` **del
//! usuario** (HKCU), en la entrada cuya ruta es este .exe: `IsPromoted` 1 =
//! visible; 0 o ausente = dentro de la flecha. Es lo mismo que cambia
//! Configuración > Barra de tareas > Otros iconos de la bandeja.
//!
//! Mixer lo activa una sola vez (la primera que arranca con esta opción).
//! Después manda Windows: si el usuario lo oculta, solo se lee.

use std::path::Path;
use std::time::Duration;

use tauri::{AppHandle, Manager};
use windows_registry::{CURRENT_USER, Key};

use crate::{logs, tr, trf};

const ICONS: &str = r"Control Panel\NotifyIconSettings";
const EXE: &str = "ExecutablePath";
const VISIBLE: &str = "IsPromoted";

/// Windows crea la entrada poco después de mostrar el icono por primera vez.
const TRIES: u32 = 20;
const RETRY: Duration = Duration::from_millis(500);

/// Windows abrevia algunas carpetas con su código (`{6D80…}\Mixer\mixer.exe`
/// para Archivos de programa): ahí se compara lo que sigue.
fn is_same_exe(stored: &str, exe: &str) -> bool {
    let (stored, exe) = (stored.to_lowercase(), exe.to_lowercase());
    match stored.strip_prefix('{').and_then(|s| s.split_once('}')) {
        Some((_, rest)) => rest.len() > 1 && rest.starts_with('\\') && exe.ends_with(rest),
        None => stored == exe,
    }
}

/// Nombres de las entradas de este .exe (normalmente una).
fn entries(exe: &Path) -> Vec<String> {
    let exe = exe.to_string_lossy();
    let Ok(icons) = CURRENT_USER.open(ICONS) else {
        return Vec::new();
    };
    let Ok(names) = icons.keys() else {
        return Vec::new();
    };
    names
        .filter(|name| {
            icons
                .open(name)
                .and_then(|key| key.get_string(EXE))
                .is_ok_and(|stored| is_same_exe(&stored, &exe))
        })
        .collect()
}

fn open_entries(write: bool) -> Vec<Key> {
    let Ok(exe) = std::env::current_exe() else {
        return Vec::new();
    };
    entries(&exe)
        .iter()
        .filter_map(|name| {
            let mut options = CURRENT_USER.options();
            options.read();
            if write {
                options.write();
            }
            options.open(format!(r"{ICONS}\{name}")).ok()
        })
        .collect()
}

/// Lo que dice Windows ahora; `None` si aún no conoce el icono.
fn is_visible() -> Option<bool> {
    let keys = open_entries(false);
    (!keys.is_empty()).then(|| {
        keys.iter()
            .any(|key| key.get_u32(VISIBLE).unwrap_or(0) != 0)
    })
}

/// Muestra u oculta el icono. No escribe si ya está así.
pub fn set(visible: bool) -> Result<(), String> {
    if is_visible() == Some(visible) {
        return Ok(());
    }
    let keys = open_entries(true);
    if keys.is_empty() {
        return Err(tr!(
            "Windows todavía no conoce el icono de Mixer. Prueba de nuevo en un momento.",
            "Windows doesn't know Mixer's icon yet. Try again in a moment."
        )
        .into());
    }
    for key in keys {
        key.set_u32(VISIBLE, u32::from(visible)).map_err(|e| {
            trf!(
                "No se pudo cambiar el icono junto al reloj: {e}",
                "Couldn't change the icon next to the clock: {e}"
            )
        })?;
    }
    Ok(())
}

/// Al arrancar: la primera vez muestra el icono (esperando a que Windows lo
/// conozca); después copia lo que diga Windows.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        for _ in 0..TRIES {
            if sync(&app) {
                return;
            }
            std::thread::sleep(RETRY);
        }
        logs::warn("Windows no registró el icono de la bandeja: no se pudo dejar visible");
    });
}

/// Al volver a la ventana: el usuario pudo cambiarlo en Windows.
pub fn refresh(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || sync(&app));
}

/// `false` si Windows aún no conoce el icono.
fn sync(app: &AppHandle) -> bool {
    let Some(actual) = is_visible() else {
        return false;
    };
    let Some(tray) = app.try_state::<crate::tray::Tray>() else {
        return false;
    };
    // `None`: nunca se ha aplicado.
    let wanted = match tray.settings().tray_visible {
        None => true,
        Some(saved) if saved == actual => return true,
        Some(_) => actual,
    };
    let patch = crate::state::SettingsPatch {
        tray_visible: Some(wanted),
        ..Default::default()
    };
    if let Err(e) = crate::tray::patch_settings(app, patch) {
        logs::warn(&e);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::is_same_exe;

    #[test]
    fn matches_only_this_exe() {
        let exe = r"C:\Program Files\Mixer\mixer.exe";
        assert!(is_same_exe(r"c:\program files\mixer\Mixer.exe", exe));
        assert!(is_same_exe(
            r"{6D809377-6AF0-444B-8957-A3773F02200E}\Mixer\mixer.exe",
            exe
        ));
        assert!(!is_same_exe(r"D:\Mixer\target\debug\mixer.exe", exe));
        assert!(!is_same_exe(
            r"{6D809377-6AF0-444B-8957-A3773F02200E}\Otro\mixer.exe",
            exe
        ));
        assert!(!is_same_exe("{6D80}", exe));
        assert!(!is_same_exe("", exe));
    }
}
