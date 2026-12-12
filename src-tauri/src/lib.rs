//! Librería de Mixer: todo lo que comparten la app y los ejemplos.
//!
//! Reglas que el compilador hace cumplir:
//! - `unsafe` prohibido fuera de `audio/` (ahí se permite y cada bloque lleva `// SAFETY:`).
//! - Nada de `unwrap()` / `expect()` fuera de las pruebas.
#![deny(unsafe_code)]
#![deny(clippy::undocumented_unsafe_blocks)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

pub mod appkind;
#[allow(unsafe_code)]
pub mod audio;
pub mod autostart;
pub mod changelog;
pub mod commands;
pub mod device_notice;
pub mod effects;
pub mod encode;
pub mod engine;
pub mod i18n;
pub mod logs;
pub mod mini;
pub mod osd;
pub mod sound;
pub mod state;
pub mod tray;
pub mod tray_pin;
pub mod updater;
pub mod voz;

use serde_json::Value;
use tauri::{Emitter, Manager};

use crate::engine::{EngineHandle, Request, UiSink, events};
use crate::state::{ConfigStore, Settings};
use crate::tray::Tray;

/// Evento para la ventana: cambió el estado maximizado.
const WINDOW_MAXIMIZED: &str = "window-maximized";

/// Manda los eventos del motor a la ventana (y a la bandeja el silencio del
/// Maestro y el estado del micrófono).
struct TauriUi(tauri::AppHandle);

impl UiSink for TauriUi {
    fn emit(&self, event: &str, payload: Value) {
        if event == events::MASTER_CHANGED
            && let Some(tray) = self.0.try_state::<Tray>()
        {
            tray.set_muted(payload["muted"].as_bool().unwrap_or(false));
        }
        if event == events::MIC_CHANGED
            && let Some(tray) = self.0.try_state::<Tray>()
        {
            tray.set_mic(tray::MicBadge::from_mic(&payload));
        }
        let _ = self.0.emit(event, payload);
    }

    fn mic_osd(&self, muted: bool, position: state::OsdPosition, hold: bool) {
        osd::show(&self.0, muted, position, hold);
    }

    fn mic_osd_hide(&self) {
        osd::hide(&self.0);
    }

    fn mic_osd_held_muted(&self, muted: bool) {
        osd::held_muted(&self.0, muted);
    }

    fn volume_osd(&self, view: engine::VolumeOsd, position: state::OsdPosition) {
        osd::show_volume(&self.0, view, position);
    }

    fn device_osd(&self, view: device_notice::DeviceOsd, position: state::OsdPosition) {
        osd::show_device(&self.0, view, position);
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
    let autostarted = std::env::args().any(|arg| arg == tray::AUTOSTART_ARG);

    let app = tauri::Builder::default()
        // Primero: si ya hay un Mixer abierto, este avisa a aquel y termina.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::show_main(app);
        }))
        // Solo se usa desde Rust, al pulsar "Buscar actualizaciones…".
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(updater::Updates::default())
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
            commands::reset_audio,
            commands::install_update,
            commands::set_settings,
            commands::check_updates,
            commands::dismiss_update_notes,
            commands::app_version,
            commands::release_notes,
            commands::window_minimize,
            commands::window_toggle_maximize,
            commands::window_close,
            commands::window_start_drag,
            commands::window_is_maximized,
            commands::window_ready,
            commands::set_mic_order,
            commands::set_channel_order,
            commands::set_device_enabled,
            commands::forget_device,
            commands::set_mic_volume,
            commands::set_mic_mute,
            commands::set_mic_listen,
            commands::set_dial_channel,
            commands::set_mic_hotkey,
            commands::osd_ready,
            commands::mini_ready,
            commands::mini_open_main,
            commands::mini_close,
            commands::set_voz_enabled,
            commands::install_voz,
            commands::get_voz_settings,
            commands::set_voz_settings,
            commands::remove_voz,
            commands::get_voz_meters,
            commands::stop_voz_meters,
            commands::save_voz_preset,
            commands::delete_voz_preset,
            commands::get_devices_overview,
            commands::get_sound_settings,
            commands::get_sound_meters,
            commands::stop_sound_meters,
            commands::set_sound_settings,
            commands::install_sound,
            commands::get_effects_health,
            commands::fix_effects,
            commands::dismiss_effects,
            commands::get_effect_sources,
            commands::remove_sound,
            commands::save_sound_preset,
            commands::delete_sound_preset,
        ])
        .setup(move |app| {
            // El de Windows hasta leer la config: una instalación nueva crea
            // sus canales de ejemplo en ese idioma.
            i18n::set(i18n::Language::Auto);
            let engine = EngineHandle::spawn(store, TauriUi(app.handle().clone()))?;
            // Estado inicial para la bandeja y el inicio con Windows.
            let state = engine.requester().request(Request::GetState);
            let loaded = state
                .as_ref()
                .ok()
                .and_then(|s| serde_json::from_value::<Settings>(s["settings"].clone()).ok());
            let muted = state
                .as_ref()
                .ok()
                .and_then(|s| s["master"]["muted"].as_bool())
                .unwrap_or(false);
            // Si el motor no respondió no se toca el inicio con Windows: los
            // valores por defecto podrían deshacer lo que eligió el usuario.
            let settings = match loaded {
                Some(mut settings) => {
                    let actual = tray::reconcile_autostart(settings.start_with_windows);
                    if actual != settings.start_with_windows {
                        settings.start_with_windows = actual;
                        engine.post(Request::SetSettings {
                            settings: settings.clone(),
                        });
                    }
                    settings
                }
                None => {
                    logs::warn(
                        "El motor no dio la config al arrancar; se usan valores por defecto",
                    );
                    Settings::default()
                }
            };
            app.manage(engine);

            let handle = app.handle();
            app.manage(tray::create(handle, &settings, muted)?);
            // El silencio pudo cambiar (dial, tecla) mientras se creaba la
            // bandeja, y ese aviso no la encontró: se vuelve a mandar.
            app.state::<EngineHandle>().post(Request::EmitMaster);
            app.state::<EngineHandle>().post(Request::EmitMic);
            tray::apply_theme(handle, settings.theme);
            tray_pin::start(handle);

            let window_state = app
                .state::<EngineHandle>()
                .requester()
                .request(Request::GetWindowState)
                .ok()
                .and_then(|value| serde_json::from_value::<state::WindowState>(value).ok())
                .filter(state::WindowState::is_plausible);
            if let Some(window_state) = window_state {
                tray::restore_window(handle, window_state);
            }

            // La ventana arranca oculta (tauri.conf.json): se muestra salvo que
            // Windows haya iniciado Mixer y la config pida empezar minimizado.
            // Espera a que la interfaz pinte con su tema (sin destello oscuro).
            if !(autostarted && settings.start_minimized) {
                tray::show_once_ready(handle);
            }
            Ok(())
        })
        // Minimizar, restaurar, enfocar: decidir si se leen los niveles.
        .on_window_event(|window, event| {
            // El mezclador pequeño: se oculta al cerrarlo o al perder el foco.
            // Lo demás (tamaño guardado, niveles, micrófono) es de la grande.
            // El aviso del micrófono no hace nada con sus eventos.
            if window.label() == osd::OSD_WINDOW {
                return;
            }
            if window.label() == mini::MINI_WINDOW {
                match event {
                    tauri::WindowEvent::CloseRequested { api, .. } => {
                        api.prevent_close();
                        mini::hide(window.app_handle());
                    }
                    tauri::WindowEvent::Focused(false) => mini::hide(window.app_handle()),
                    _ => {}
                }
                return;
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                // Cerrar = ocultar en la bandeja. Para salir: "Salir" en la bandeja.
                api.prevent_close();
                tray::hide_main(window.app_handle());
                return;
            }
            if matches!(
                event,
                tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_)
            ) {
                tray::remember_window(window);
            }
            if let tauri::WindowEvent::Resized(_) = event {
                // Para el botón maximizar/restaurar de la barra propia.
                let _ = window.emit_to(
                    window.label(),
                    WINDOW_MAXIMIZED,
                    window.is_maximized().unwrap_or(false),
                );
            }
            if let tauri::WindowEvent::Focused(focused) = event
                && let Some(engine) = window.try_state::<EngineHandle>()
            {
                // El micrófono del medidor solo se abre con Mixer enfocado.
                engine.post(Request::SetWindowFocused { focused: *focused });
                if *focused {
                    tray_pin::refresh(window.app_handle());
                }
            }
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
