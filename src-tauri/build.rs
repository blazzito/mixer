use sha2::{Digest, Sha256};

fn main() {
    voz_setup_hash();
    // Declarar los comandos propios genera un permiso "allow-<comando>" para
    // cada uno; sin él en capabilities/default.json, la interfaz no puede
    // invocarlo. Debe coincidir con `commands::NAMES`.
    let commands = &[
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
        "set_dial_channel",
        "set_mic_hotkey",
        "osd_ready",
        "mini_ready",
        "mini_open_main",
        "mini_close",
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
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(commands));
    if let Err(err) = tauri_build::try_build(attributes) {
        panic!("tauri_build falló: {err:#}");
    }
}

/// Huella SHA-256 del ayudante de "Mejorar voz" que va en el instalador:
/// Mixer la comprueba antes de pedir administrador (`voz::verified_setup`).
/// Solo en `release`; en desarrollo queda vacía y no se comprueba. Si falta
/// el ayudante (una compilación sin `npm run build:voz`), avisa y la deja
/// vacía: en `release`, sin huella Mixer se niega a ejecutarlo.
fn voz_setup_hash() {
    const SETUP: &str = "../voz/target/release/mixer-voz-setup.exe";
    println!("cargo:rerun-if-changed={SETUP}");
    let release = std::env::var("PROFILE").is_ok_and(|p| p == "release");
    let hash = if release {
        match std::fs::read(SETUP) {
            Ok(bytes) => Sha256::digest(&bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>(),
            Err(e) => {
                println!("cargo:warning=falta {SETUP} ({e}): antes, npm run build:voz");
                String::new()
            }
        }
    } else {
        String::new()
    };
    println!("cargo:rustc-env=MIXER_VOZ_SETUP_SHA256={hash}");
}
