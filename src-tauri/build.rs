fn main() {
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
    ];
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(commands));
    if let Err(err) = tauri_build::try_build(attributes) {
        panic!("tauri_build falló: {err:#}");
    }
}
