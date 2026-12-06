// Evita que se abra una consola junto a la ventana en compilaciones release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// Todo el unsafe vive en mixer_lib::audio.
#![deny(unsafe_code)]

fn main() {
    if let Err(err) = mixer_lib::run() {
        mixer_lib::logs::error(&format!("Mixer no pudo arrancar: {err}"));
        eprintln!("Mixer no pudo arrancar: {err}");
        std::process::exit(1);
    }
}
