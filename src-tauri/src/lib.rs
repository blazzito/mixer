//! Librería de Mixer: todo lo que comparten la app y los ejemplos.
//!
//! Reglas que el compilador hace cumplir:
//! - `unsafe` prohibido fuera de `audio/` (ahí se permite y cada bloque lleva `// SAFETY:`).
//! - Nada de `unwrap()` / `expect()` fuera de las pruebas.
#![deny(unsafe_code)]
#![deny(clippy::undocumented_unsafe_blocks)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

#[allow(unsafe_code)]
pub mod audio;
pub mod commands;
pub mod encode;
pub mod engine;
pub mod logs;
pub mod state;

use serde_json::Value;
use tauri::{Emitter, Manager};

use crate::engine::{EngineHandle, UiSink};
use crate::state::ConfigStore;

/// Manda los eventos del motor a la ventana.
struct TauriUi(tauri::AppHandle);

impl UiSink for TauriUi {
    fn emit(&self, event: &str, payload: Value) {
        let _ = self.0.emit(event, payload);
    }
}

/// Los medidores solo se leen con la ventana visible y sin minimizar; así,
/// con la ventana oculta el motor duerme y la CPU queda en ~0 %.
fn sync_levels<M: Manager<tauri::Wry>>(manager: &M, visible: bool, minimized: bool) {
    if let Some(engine) = manager.try_state::<EngineHandle>() {
        engine.post(engine::Request::SetLevelsEnabled {
            enabled: visible && !minimized,
        });
    }
}

/// Arranca la app. Devuelve un error legible si no puede.
pub fn run() -> Result<(), String> {
    let dir = ConfigStore::default_dir().ok_or("No se encontró la carpeta %APPDATA%.")?;
    logs::init(dir.join("logs"));
    logs::install_panic_hook();
    let store = ConfigStore::new(dir);

    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::set_master,
            commands::set_channel_volume,
            commands::set_channel_mute,
            commands::set_channel_device,
            commands::assign_app,
            commands::create_channel,
            commands::update_channel,
            commands::delete_channel,
            commands::reorder_channels,
            commands::get_app_icon,
        ])
        .setup(move |app| {
            let engine = EngineHandle::spawn(store, TauriUi(app.handle().clone()))?;
            app.manage(engine);
            if let Some(window) = app.get_webview_window("main") {
                let visible = window.is_visible().unwrap_or(false);
                let minimized = window.is_minimized().unwrap_or(true);
                sync_levels(&window, visible, minimized);
            }
            Ok(())
        })
        // Minimizar, restaurar, enfocar: decidir si se leen los niveles.
        .on_window_event(|window, event| {
            if matches!(
                event,
                tauri::WindowEvent::Resized(_) | tauri::WindowEvent::Focused(_)
            ) {
                let visible = window.is_visible().unwrap_or(false);
                let minimized = window.is_minimized().unwrap_or(true);
                sync_levels(window, visible, minimized);
            }
        })
        .build(tauri::generate_context!())
        .map_err(|e| e.to_string())?;

    app.run(|handle, event| {
        if let tauri::RunEvent::Exit = event {
            // Guarda la config pendiente y suelta COM en orden antes de salir.
            if let Some(engine) = handle.try_state::<EngineHandle>() {
                engine.shutdown();
            }
        }
    });
    Ok(())
}
