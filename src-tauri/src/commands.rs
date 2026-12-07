//! Comandos que la interfaz puede invocar. Solo traducen argumentos a una
//! [`Request`] del motor: toda la validación ocurre en Rust (state.rs/engine.rs).
//!
//! Esperar al motor bloquea, así que cada comando lo hace dentro de
//! `spawn_blocking`: ni la ventana ni los hilos del runtime async se detienen.

use tauri::{Manager, State};

use crate::engine::{EngineHandle, Reply, Request};
use crate::state::ChannelPatch;

/// Lista de comandos para el manifiesto de permisos (build.rs la repite).
pub const NAMES: &[&str] = &[
    "get_state",
    "set_master",
    "set_channel_volume",
    "set_channel_mute",
    "set_channel_device",
    "assign_app",
    "create_channel",
    "update_channel",
    "delete_channel",
    "reorder_channels",
    "get_app_icon",
    "reset_audio",
    "install_update",
    "set_settings",
    "check_updates",
    "dismiss_update_notes",
    "app_version",
    "window_minimize",
    "window_toggle_maximize",
    "window_close",
    "window_start_drag",
    "window_is_maximized",
    "window_ready",
    "set_mic_device",
    "set_mic_volume",
    "set_mic_mute",
    "set_mic_listen",
    "set_mic_hotkey",
    "osd_ready",
    "mini_ready",
    "mini_open_main",
    "mini_close",
    "set_dial_channel",
    "set_voz_enabled",
    "install_voz",
];

async fn call(engine: State<'_, EngineHandle>, request: Request) -> Reply {
    let requester = engine.requester();
    tauri::async_runtime::spawn_blocking(move || requester.request(request))
        .await
        .map_err(|_| "El motor de audio no respondió.".to_string())?
}

#[tauri::command]
pub async fn get_state(engine: State<'_, EngineHandle>) -> Reply {
    call(engine, Request::GetState).await
}

#[tauri::command]
pub async fn set_master(
    engine: State<'_, EngineHandle>,
    volume: Option<f32>,
    muted: Option<bool>,
) -> Reply {
    call(engine, Request::SetMaster { volume, muted }).await
}

#[tauri::command]
pub async fn set_channel_volume(engine: State<'_, EngineHandle>, id: String, volume: f32) -> Reply {
    call(engine, Request::SetChannelVolume { id, volume }).await
}

#[tauri::command]
pub async fn set_channel_mute(engine: State<'_, EngineHandle>, id: String, muted: bool) -> Reply {
    call(engine, Request::SetChannelMute { id, muted }).await
}

#[tauri::command]
pub async fn set_channel_device(
    engine: State<'_, EngineHandle>,
    id: String,
    device_id: Option<String>,
) -> Reply {
    call(engine, Request::SetChannelDevice { id, device_id }).await
}

#[tauri::command]
pub async fn assign_app(
    engine: State<'_, EngineHandle>,
    exe: String,
    channel_id: Option<String>,
) -> Reply {
    call(engine, Request::AssignApp { exe, channel_id }).await
}

#[tauri::command]
pub async fn create_channel(
    engine: State<'_, EngineHandle>,
    name: String,
    icon: String,
    color: String,
) -> Reply {
    call(engine, Request::CreateChannel { name, icon, color }).await
}

#[tauri::command]
pub async fn update_channel(
    engine: State<'_, EngineHandle>,
    id: String,
    patch: ChannelPatch,
) -> Reply {
    call(engine, Request::UpdateChannel { id, patch }).await
}

#[tauri::command]
pub async fn delete_channel(engine: State<'_, EngineHandle>, id: String) -> Reply {
    call(engine, Request::DeleteChannel { id }).await
}

#[tauri::command]
pub async fn reorder_channels(engine: State<'_, EngineHandle>, ids: Vec<String>) -> Reply {
    call(engine, Request::ReorderChannels { ids }).await
}

/// Ícono de una app (data URL PNG) o `null`. Se pide al dibujar cada app.
#[tauri::command]
pub async fn get_app_icon(engine: State<'_, EngineHandle>, exe: String) -> Reply {
    call(engine, Request::GetAppIcon { exe }).await
}

/// "Restablecer audio de Windows" (la ventana lo pide tras confirmar).
/// Devuelve el estado nuevo.
#[tauri::command]
pub async fn reset_audio(engine: State<'_, EngineHandle>) -> Reply {
    call(engine, Request::ResetAudio).await
}

/// "Actualizar" en el aviso de versión nueva. Sin argumentos: solo instala
/// la que encontró la bandeja (con la firma verificada por el plugin).
#[tauri::command]
pub async fn install_update(app: tauri::AppHandle) -> Result<(), String> {
    crate::updater::install(app).await
}

/// Ajustes desde la ventana de configuración: solo los campos que cambian.
/// Serde ya rechaza valores inválidos (tema desconocido, campos extra).
#[tauri::command]
pub fn set_settings(
    app: tauri::AppHandle,
    patch: crate::state::SettingsPatch,
) -> Result<(), String> {
    crate::tray::patch_settings(&app, patch)
}

/// La interfaz ya pintó (con su tema): ahora sí se muestra la ventana.
#[tauri::command]
pub fn window_ready(app: tauri::AppHandle) {
    crate::tray::show_when_ready(&app);
}

/// "Buscar actualizaciones" en la configuración (igual que en la bandeja).
#[tauri::command]
pub fn check_updates(app: tauri::AppHandle) {
    crate::updater::check(&app);
}

/// Las notas de la versión ya se vieron.
#[tauri::command]
pub fn dismiss_update_notes(engine: State<'_, EngineHandle>) {
    engine.post(Request::DismissUpdateNotes);
}

/// Micrófono predeterminado de Windows. Devuelve el estado nuevo del micrófono.
#[tauri::command]
pub async fn set_mic_device(engine: State<'_, EngineHandle>, device_id: String) -> Reply {
    call(engine, Request::SetMicDevice { device_id }).await
}

#[tauri::command]
pub async fn set_mic_volume(engine: State<'_, EngineHandle>, volume: f32) -> Reply {
    call(engine, Request::SetMicVolume { volume }).await
}

#[tauri::command]
pub async fn set_mic_mute(engine: State<'_, EngineHandle>, muted: bool) -> Reply {
    call(engine, Request::SetMicMute { muted }).await
}

/// "Escuchar este dispositivo" del micrófono predeterminado.
#[tauri::command]
pub async fn set_mic_listen(engine: State<'_, EngineHandle>, enabled: bool) -> Reply {
    call(engine, Request::SetMicListen { enabled }).await
}

/// "Mejorar voz": encender o apagar el efecto en el micrófono predeterminado.
#[tauri::command]
pub async fn set_voz_enabled(engine: State<'_, EngineHandle>, enabled: bool) -> Reply {
    call(engine, Request::SetVozEnabled { enabled }).await
}

/// "Mejorar voz": instalar el efecto en el micrófono predeterminado. Abre la
/// ventana de permisos de Windows (lo único de Mixer que pide administrador)
/// y espera al ayudante; después Mixer vuelve a mirar el micrófono.
#[tauri::command]
pub async fn install_voz(engine: State<'_, EngineHandle>) -> Reply {
    use crate::audio::elevate::{self, Elevated};
    use crate::voz;

    let requester = engine.requester();
    let target = call(engine.clone(), Request::VozInstallTarget).await?;
    let mic = target
        .as_str()
        .ok_or("No hay ningún micrófono.")?
        .to_string();
    let exe = voz::setup_exe().ok_or("Falta el instalador de Mejorar voz.")?;
    let args = voz::install_args(&mic).ok_or("Micrófono no válido.")?;
    let outcome = tauri::async_runtime::spawn_blocking(move || elevate::run(&exe, &args))
        .await
        .map_err(|_| "El instalador no respondió.".to_string())?;
    // Pase lo que pase, la tarjeta muestra el estado real.
    let _ = tauri::async_runtime::spawn_blocking(move || requester.request(Request::EmitMic)).await;
    match outcome {
        Ok(Elevated::Exited(0)) => Ok(serde_json::Value::Null),
        Ok(Elevated::Cancelled) => Err("Instalación cancelada.".into()),
        Ok(Elevated::Exited(voz::SETUP_NOT_LOADED)) => {
            Err("Windows no cargó Mejorar voz en este micrófono. Quedó como estaba.".into())
        }
        Ok(Elevated::Exited(code)) => {
            crate::logs::warn(&format!("El instalador de Mejorar voz terminó con {code}"));
            Err("No se pudo instalar Mejorar voz. Quedó como estaba.".into())
        }
        Err(e) => {
            crate::logs::warn(&format!("Instalador de Mejorar voz: {e}"));
            Err("No se pudo abrir el instalador de Mejorar voz.".into())
        }
    }
}

/// Versión instalada, para mostrarla en la configuración.
#[tauri::command]
pub fn app_version(app: tauri::AppHandle) -> String {
    app.package_info().version.to_string()
}

// --- Barra de título propia ------------------------------------------------------
// La ventana no tiene la barra de Windows; estos comandos solo actúan sobre la
// ventana que los llama (sin dar a la interfaz permisos de ventana de Tauri).

#[tauri::command]
pub fn window_minimize(window: tauri::WebviewWindow) {
    let _ = window.minimize();
}

#[tauri::command]
pub fn window_toggle_maximize(window: tauri::WebviewWindow) {
    if window.is_maximized().unwrap_or(false) {
        let _ = window.unmaximize();
    } else {
        let _ = window.maximize();
    }
}

/// Cerrar = ocultar en la bandeja, igual que antes con la X de Windows.
#[tauri::command]
pub fn window_close(window: tauri::WebviewWindow) {
    crate::tray::hide_main(window.app_handle());
}

/// Arrastrar la ventana desde la barra (con el botón del mouse apretado).
#[tauri::command]
pub fn window_start_drag(window: tauri::WebviewWindow) {
    let _ = window.start_dragging();
}

#[tauri::command]
pub fn window_is_maximized(window: tauri::WebviewWindow) -> bool {
    window.is_maximized().unwrap_or(false)
}

#[cfg(test)]
mod tests {
    /// build.rs, capabilities/default.json y `NAMES` deben listar los mismos comandos.
    #[test]
    fn manifiesto_y_permisos_coinciden() {
        let build = include_str!("../build.rs");
        let capabilities = include_str!("../capabilities/default.json");
        let mini = include_str!("../capabilities/mini.json");
        let osd = include_str!("../capabilities/osd.json");
        for name in super::NAMES {
            assert!(
                build.contains(&format!("\"{name}\"")),
                "{name} falta en build.rs"
            );
            let permission = format!("\"allow-{}\"", name.replace('_', "-"));
            // Los del mezclador pequeño y del aviso, solo en sus permisos.
            let own = if name.starts_with("mini_") {
                mini
            } else if name.starts_with("osd_") {
                osd
            } else {
                capabilities
            };
            assert!(
                own.contains(&permission),
                "{permission} falta en capabilities"
            );
            if !std::ptr::eq(own, capabilities) {
                assert!(
                    !capabilities.contains(&permission),
                    "{permission} no va en la ventana grande"
                );
            }
        }
        assert_eq!(
            build.matches("\",").count(),
            super::NAMES.len(),
            "build.rs tiene comandos de más"
        );
    }
}

/// Canal que mueve el dial (las teclas de volumen); `null` = ninguno.
#[tauri::command]
pub async fn set_dial_channel(engine: State<'_, EngineHandle>, id: Option<String>) -> Reply {
    call(engine, Request::SetDialChannel { id }).await
}

/// Atajo de teclado del micrófono; `null` = ninguno.
#[tauri::command]
pub async fn set_mic_hotkey(
    engine: State<'_, EngineHandle>,
    hotkey: Option<crate::state::MicHotkey>,
) -> Reply {
    call(engine, Request::SetMicHotkey { hotkey }).await
}

/// La ventana del aviso del micrófono ya cargó.
#[tauri::command]
pub fn osd_ready(window: tauri::WebviewWindow) -> Result<(), String> {
    if window.label() != crate::osd::OSD_WINDOW {
        return Err("Solo para el aviso del micrófono.".into());
    }
    crate::osd::ready(window.app_handle());
    Ok(())
}

// --- Mezclador pequeño -----------------------------------------------------------

/// Tamaño posible del mezclador pequeño, en píxeles lógicos (lo que pida la
/// interfaz se ajusta a este rango).
const MINI_WIDTH: (f64, f64) = (160.0, 1600.0);
const MINI_HEIGHT: (f64, f64) = (40.0, 600.0);

/// El mezclador pequeño ya pintó con su tamaño: se coloca y se muestra.
#[tauri::command]
pub fn mini_ready(window: tauri::WebviewWindow, width: f64, height: f64) -> Result<(), String> {
    if window.label() != crate::mini::MINI_WINDOW {
        return Err("Solo para el mezclador pequeño.".into());
    }
    if !width.is_finite() || !height.is_finite() {
        return Err("Tamaño no válido.".into());
    }
    let width = width.clamp(MINI_WIDTH.0, MINI_WIDTH.1);
    let height = height.clamp(MINI_HEIGHT.0, MINI_HEIGHT.1);
    crate::mini::show(window.app_handle(), width, height);
    Ok(())
}

/// "Abrir Mixer" en el mezclador pequeño.
#[tauri::command]
pub fn mini_open_main(app: tauri::AppHandle) {
    crate::mini::hide(&app);
    crate::tray::show_main(&app);
}

/// La X del mezclador pequeño (o Esc).
#[tauri::command]
pub fn mini_close(app: tauri::AppHandle) {
    crate::mini::hide(&app);
}
