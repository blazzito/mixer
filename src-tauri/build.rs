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
    ];
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(commands));
    if let Err(err) = tauri_build::try_build(attributes) {
        panic!("tauri_build falló: {err:#}");
    }
}
