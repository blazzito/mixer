//! Comandos que la interfaz puede invocar. Solo traducen argumentos a una
//! [`Request`] del motor: toda la validación ocurre en Rust (state.rs/engine.rs).
//!
//! Esperar al motor bloquea, así que cada comando lo hace dentro de
//! `spawn_blocking`: ni la ventana ni los hilos del runtime async se detienen.

use tauri::{Manager, State};

use crate::engine::{EngineHandle, Reply, Request};
use crate::state::ChannelPatch;
use crate::{tr, trf};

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
    "release_notes",
    "window_minimize",
    "window_toggle_maximize",
    "window_close",
    "window_start_drag",
    "window_is_maximized",
    "window_ready",
    "set_mic_order",
    "set_channel_order",
    "set_device_enabled",
    "forget_device",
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
    "get_voz_settings",
    "set_voz_settings",
    "remove_voz",
    "get_voz_meters",
    "stop_voz_meters",
    "save_voz_preset",
    "delete_voz_preset",
    "get_devices_overview",
    "get_sound_settings",
    "get_sound_meters",
    "stop_sound_meters",
    "set_sound_settings",
    "get_effects_health",
    "fix_effects",
    "dismiss_effects",
    "get_effect_sources",
    "install_sound",
    "remove_sound",
    "save_sound_preset",
    "delete_sound_preset",
];

async fn call(engine: State<'_, EngineHandle>, request: Request) -> Reply {
    let requester = engine.requester();
    tauri::async_runtime::spawn_blocking(move || requester.request(request))
        .await
        .map_err(|_| {
            tr!(
                "El motor de audio no respondió.",
                "The audio engine didn't respond."
            )
            .to_string()
        })?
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
    // Aquí la interfaz ya escucha: si hay versión nueva, el aviso le llega.
    crate::updater::check_on_start(&app);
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

/// Prioridad de micrófonos: el primero conectado es el predeterminado de
/// Windows. Devuelve el estado nuevo del micrófono.
#[tauri::command]
pub async fn set_mic_order(engine: State<'_, EngineHandle>, order: Vec<String>) -> Reply {
    call(engine, Request::SetMicOrder { order }).await
}

/// Prioridad de salidas de un canal: suena la primera conectada.
#[tauri::command]
pub async fn set_channel_order(
    engine: State<'_, EngineHandle>,
    id: String,
    order: Vec<String>,
) -> Reply {
    call(engine, Request::SetChannelOrder { id, order }).await
}

/// Olvida un dispositivo desconectado que Mixer recordaba.
#[tauri::command]
pub async fn forget_device(engine: State<'_, EngineHandle>, device_id: String) -> Reply {
    call(engine, Request::ForgetDevice { device_id }).await
}

/// Habilita o deshabilita en Windows una salida o un micrófono (como el
/// panel de Sonido). Solo dispositivos de las listas de Mixer.
#[tauri::command]
pub async fn set_device_enabled(
    engine: State<'_, EngineHandle>,
    device_id: String,
    enabled: bool,
) -> Reply {
    call(engine, Request::SetDeviceEnabled { device_id, enabled }).await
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

/// Micrófono predeterminado (id de Windows), para "Mejorar voz".
async fn voz_mic(engine: &State<'_, EngineHandle>) -> Result<String, String> {
    let target = call(engine.clone(), Request::VozInstallTarget).await?;
    target
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| tr!("No hay ningún micrófono.", "There's no microphone.").to_string())
}

/// "Mejorar voz": todos los ajustes del micrófono predeterminado (panel).
#[tauri::command]
pub async fn get_voz_settings(engine: State<'_, EngineHandle>) -> Reply {
    let mic = voz_mic(&engine).await?;
    let settings = crate::voz::settings(&mic)?;
    serde_json::to_value(settings).map_err(|e| e.to_string())
}

/// "Mejorar voz": medidores del panel (`null` mientras no lleguen). Llamarlo
/// es lo que le pide al efecto que mida; `stop_voz_meters` lo apaga.
#[tauri::command]
pub async fn get_voz_meters(engine: State<'_, EngineHandle>) -> Reply {
    let mic = voz_mic(&engine).await?;
    let meters = crate::voz::meters(&mic)?;
    serde_json::to_value(meters).map_err(|e| e.to_string())
}

/// "Mejorar voz": guarda las bandas del ecualizador como preajuste propio
/// (con el nombre de uno que ya existe, lo reemplaza).
#[tauri::command]
pub async fn save_voz_preset(
    engine: State<'_, EngineHandle>,
    name: String,
    bands: Vec<crate::voz::BandView>,
) -> Reply {
    call(engine, Request::SaveVozPreset { name, bands }).await
}

/// "Mejorar voz": borra un preajuste propio.
#[tauri::command]
pub async fn delete_voz_preset(engine: State<'_, EngineHandle>, name: String) -> Reply {
    call(engine, Request::DeleteVozPreset { name }).await
}

/// "Mejorar voz": el panel se cerró, el efecto deja de medir.
#[tauri::command]
pub fn stop_voz_meters() {
    crate::voz::stop_meters();
}

/// "Mejorar voz": guarda los ajustes (Rust los valida y acota). El efecto
/// los toma en vivo.
#[tauri::command]
pub async fn set_voz_settings(
    engine: State<'_, EngineHandle>,
    settings: crate::voz::VozSettings,
) -> Reply {
    let mic = voz_mic(&engine).await?;
    crate::voz::set_settings(&mic, &settings).map_err(|e| {
        crate::logs::warn(&format!("Mejorar voz: {e}"));
        tr!(
            "No se pudieron guardar los ajustes de Mejorar voz.",
            "Couldn't save the Enhance voice settings.",
        )
        .to_string()
    })?;
    // La tarjeta de la columna muestra un resumen.
    call(engine, Request::EmitMic).await
}

/// Qué hace el ayudante (con la ventana de permisos de Windows).
#[derive(Clone, Copy)]
enum SetupTask {
    Install,
    Remove,
}

/// Ejecuta el ayudante como administrador para el micrófono predeterminado y
/// espera; después Mixer vuelve a mirar el micrófono.
/// Dónde actúa el ayudante: el micrófono predeterminado (Mejorar voz) o una
/// salida (Mejorar sonido).
enum SetupTarget {
    Mic,
    Output(String),
}

/// Ejecuta el ayudante como administrador y espera. Leerlo y comprobarlo
/// (varios MB) va fuera del hilo de comandos; queda bloqueado contra
/// escritura hasta que termina.
async fn run_helper(
    args: String,
) -> Result<Result<crate::audio::elevate::Elevated, String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let setup = crate::voz::verified_setup()?;
        Ok::<_, String>(
            crate::audio::elevate::run(&setup.path, &args).map_err(|e| e.to_string()),
        )
    })
    .await
    .map_err(|_| {
        tr!(
            "El instalador no respondió.",
            "The installer didn't respond."
        )
        .to_string()
    })?
}

async fn run_setup(engine: State<'_, EngineHandle>, task: SetupTask, target: SetupTarget) -> Reply {
    use crate::audio::elevate::Elevated;
    use crate::voz;

    let requester = engine.requester();
    let dismisser = engine.requester();
    let (feature, device) = match target {
        SetupTarget::Mic => (
            tr!("Mejorar voz", "Enhance voice"),
            tr!("Este micrófono", "This microphone"),
        ),
        SetupTarget::Output(_) => (
            tr!("Mejorar sonido", "Enhance sound"),
            tr!("Esta salida", "This output"),
        ),
    };
    let args = match &target {
        SetupTarget::Mic => {
            let mic = voz_mic(&engine).await?;
            match task {
                SetupTask::Install => voz::install_args(&mic),
                SetupTask::Remove => voz::remove_args(&mic),
            }
            .ok_or(tr!("Micrófono no válido.", "Invalid microphone."))?
        }
        SetupTarget::Output(id) => {
            check_output(&engine, id).await?;
            match task {
                SetupTask::Install => crate::sound::install_args(id),
                SetupTask::Remove => crate::sound::remove_args(id),
            }
            .ok_or(tr!("Salida no válida.", "Invalid output."))?
        }
    };
    let outcome = run_helper(args).await?;
    // Pase lo que pase, la tarjeta muestra el estado real.
    if matches!(target, SetupTarget::Mic) {
        let _ =
            tauri::async_runtime::spawn_blocking(move || requester.request(Request::EmitMic)).await;
    }
    let verb = match task {
        SetupTask::Install => tr!("instalar", "install"),
        SetupTask::Remove => tr!("quitar", "remove"),
    };
    let device_lc = device.to_lowercase();
    if matches!(task, SetupTask::Remove) && matches!(outcome, Ok(Elevated::Exited(0))) {
        // Lo quitó el usuario: que no se le ofrezca volver a ponerlo.
        let _ = tauri::async_runtime::spawn_blocking(move || {
            dismisser.request(Request::DismissEffects)
        })
        .await;
    }
    match outcome {
        Ok(Elevated::Exited(0)) => Ok(serde_json::Value::Null),
        Ok(Elevated::Cancelled) => Err(tr!(
            "Cancelado: no se cambió nada.",
            "Cancelled: nothing was changed."
        )
        .into()),
        Ok(Elevated::Exited(voz::SETUP_VENDOR_EFFECT)) => Err(trf!(
            "{device} ya trae un efecto de audio de otro programa en el mismo sitio y {feature} todavía no puede convivir con él. No se cambió nada.",
            "{device} already has an audio effect from another program in the same place, and {feature} can't coexist with it yet. Nothing was changed."
        )),
        Ok(Elevated::Exited(voz::SETUP_NOT_LOADED)) => Err(trf!(
            "Windows no cargó {feature} en {device_lc}. Quedó como estaba.",
            "Windows didn't load {feature} on {device_lc}. It was left as it was."
        )),
        Ok(Elevated::Exited(code)) => {
            crate::logs::warn(&format!(
                "{feature}: el ayudante ({verb}) terminó con {code}"
            ));
            Err(trf!(
                "No se pudo {verb} {feature}. Quedó como estaba.",
                "Couldn't {verb} {feature}. It was left as it was."
            ))
        }
        Err(e) => {
            crate::logs::warn(&format!("{feature}: {e}"));
            Err(trf!(
                "No se pudo abrir el instalador de {feature}.",
                "Couldn't open the {feature} installer."
            ))
        }
    }
}

/// "Mejorar voz": instalar el efecto en el micrófono predeterminado. Abre la
/// ventana de permisos de Windows (lo único de Mixer que pide administrador).
#[tauri::command]
pub async fn install_voz(engine: State<'_, EngineHandle>) -> Reply {
    run_setup(engine, SetupTask::Install, SetupTarget::Mic).await
}

/// "Mejorar voz": quitarlo del micrófono predeterminado (lo deja como estaba).
#[tauri::command]
pub async fn remove_voz(engine: State<'_, EngineHandle>) -> Reply {
    run_setup(engine, SetupTask::Remove, SetupTarget::Mic).await
}

/// `device_id` es una salida conectada (lo dice el motor, no la interfaz).
async fn check_output(engine: &State<'_, EngineHandle>, device_id: &str) -> Result<(), String> {
    let request = Request::CheckOutput {
        device_id: device_id.to_owned(),
    };
    call(engine.clone(), request).await.map(|_| ())
}

/// Configuración > Dispositivos: las salidas con su "Mejorar sonido" y los
/// micrófonos con su "Mejorar voz".
#[tauri::command]
pub async fn get_devices_overview(engine: State<'_, EngineHandle>) -> Reply {
    call(engine, Request::DevicesOverview).await
}

/// "Mejorar sonido": todos los ajustes de una salida (panel).
#[tauri::command]
pub async fn get_sound_settings(engine: State<'_, EngineHandle>, device_id: String) -> Reply {
    check_output(&engine, &device_id).await?;
    let settings = crate::sound::settings(&device_id)?;
    Ok(serde_json::to_value(settings).unwrap_or(serde_json::Value::Null))
}

/// "Mejorar sonido": medidores del panel de una salida (`null` mientras no
/// lleguen). Llamarlo es lo que le pide al efecto que mida.
#[tauri::command]
pub async fn get_sound_meters(engine: State<'_, EngineHandle>, device_id: String) -> Reply {
    check_output(&engine, &device_id).await?;
    let meters = crate::sound::meters(&device_id)?;
    Ok(serde_json::to_value(meters).unwrap_or(serde_json::Value::Null))
}

/// "Mejorar sonido": el panel se cerró, el efecto deja de medir.
#[tauri::command]
pub fn stop_sound_meters() {
    crate::voz::stop_meters();
}

/// "Mejorar sonido": guarda los ajustes de una salida (Rust los valida y
/// acota). El efecto los toma en vivo.
#[tauri::command]
pub async fn set_sound_settings(
    engine: State<'_, EngineHandle>,
    device_id: String,
    settings: crate::sound::SoundSettingsView,
) -> Reply {
    check_output(&engine, &device_id).await?;
    crate::sound::set_settings(&device_id, &settings).map_err(|e| {
        crate::logs::warn(&format!("Mejorar sonido: {e}"));
        tr!(
            "No se pudieron guardar los ajustes de Mejorar sonido.",
            "Couldn't save the Enhance sound settings.",
        )
        .to_string()
    })?;
    Ok(serde_json::Value::Null)
}

/// ¿Necesitan un arreglo los efectos? (versión vieja, quitados por Windows o
/// de un dispositivo que volvió con otro código).
#[tauri::command]
pub async fn get_effects_health(engine: State<'_, EngineHandle>) -> Reply {
    call(engine, Request::EffectsHealth).await
}

/// Descarta el aviso (sigue en Configuración > Dispositivos).
#[tauri::command]
pub async fn dismiss_effects(engine: State<'_, EngineHandle>) -> Reply {
    call(engine, Request::DismissEffects).await
}

/// "Copiar ajustes de…": los demás dispositivos con ese efecto.
#[tauri::command]
pub async fn get_effect_sources(
    engine: State<'_, EngineHandle>,
    feature: crate::effects::Feature,
    device_id: String,
) -> Reply {
    call(engine, Request::EffectSources { feature, device_id }).await
}

/// Arregla los efectos: todo con un solo permiso de administrador. Qué hay
/// que arreglar lo decide el motor, no la interfaz.
#[tauri::command]
pub async fn fix_effects(engine: State<'_, EngineHandle>) -> Reply {
    use crate::audio::elevate::Elevated;

    let args = call(engine.clone(), Request::EffectsFixArgs).await?;
    let Some(args) = args.as_str() else {
        return Ok(serde_json::Value::Null); // ya no hace falta
    };
    let outcome = run_helper(args.to_owned()).await?;
    let _ = call(engine, Request::EmitMic).await;
    match outcome {
        Ok(Elevated::Exited(0)) => Ok(serde_json::Value::Null),
        Ok(Elevated::Cancelled) => Err(tr!(
            "Cancelado: no se cambió nada.",
            "Cancelled: nothing was changed."
        )
        .into()),
        Ok(Elevated::Exited(code)) => {
            crate::logs::warn(&format!("Arreglar efectos: el ayudante terminó con {code}"));
            Err(match code {
                crate::voz::SETUP_VENDOR_EFFECT => tr!(
                    "Uno de los dispositivos ya tiene un efecto de otro programa en el mismo sitio: ese no se tocó.",
                    "One of the devices already has another program's effect in the same place: that one wasn't touched."
                ),
                crate::voz::SETUP_NOT_LOADED => tr!(
                    "Windows no cargó el efecto en uno de los dispositivos.",
                    "Windows didn't load the effect on one of the devices."
                ),
                _ => tr!(
                    "No se pudieron arreglar todos los efectos.",
                    "Couldn't fix all the effects."
                ),
            }
            .into())
        }
        Err(e) => {
            crate::logs::warn(&format!("Arreglar efectos: {e}"));
            Err(tr!(
                "No se pudo abrir el instalador de los efectos.",
                "Couldn't open the effects installer."
            )
            .into())
        }
    }
}

/// "Mejorar sonido": instalarlo en una salida (pide administrador).
#[tauri::command]
pub async fn install_sound(engine: State<'_, EngineHandle>, device_id: String) -> Reply {
    run_setup(engine, SetupTask::Install, SetupTarget::Output(device_id)).await
}

/// "Mejorar sonido": quitarlo de una salida (la deja como estaba).
#[tauri::command]
pub async fn remove_sound(engine: State<'_, EngineHandle>, device_id: String) -> Reply {
    run_setup(engine, SetupTask::Remove, SetupTarget::Output(device_id)).await
}

/// "Mejorar sonido": guarda las bandas como preajuste propio.
#[tauri::command]
pub async fn save_sound_preset(
    engine: State<'_, EngineHandle>,
    name: String,
    bands: Vec<crate::voz::BandView>,
) -> Reply {
    call(engine, Request::SaveSoundPreset { name, bands }).await
}

/// "Mejorar sonido": borra un preajuste propio.
#[tauri::command]
pub async fn delete_sound_preset(engine: State<'_, EngineHandle>, name: String) -> Reply {
    call(engine, Request::DeleteSoundPreset { name }).await
}

/// Versión instalada, para mostrarla en la configuración.
#[tauri::command]
pub fn app_version(app: tauri::AppHandle) -> String {
    app.package_info().version.to_string()
}

/// Las novedades de esta versión (del CHANGELOG incluido al compilar), para
/// volver a verlas desde Configuración.
#[tauri::command]
pub fn release_notes() -> serde_json::Value {
    let version = crate::state::CURRENT_VERSION;
    serde_json::json!({
        "version": version,
        "notes": crate::changelog::notes_for(version).unwrap_or(""),
    })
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
