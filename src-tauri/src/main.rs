// Evita que se abra una consola junto a la ventana en compilaciones release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// Todo el unsafe vive en mixer_lib::audio.
#![deny(unsafe_code)]

fn main() {
    let result = tauri::Builder::default().run(tauri::generate_context!());

    if let Err(err) = result {
        // Fase 0: aún no hay registro en archivo (llega con el panic hook).
        eprintln!("Mixer no pudo arrancar: {err}");
        std::process::exit(1);
    }
}
