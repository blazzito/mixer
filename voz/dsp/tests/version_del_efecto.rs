//! Que nadie cambie el efecto sin pensar en su versión: Mixer solo ofrece
//! actualizar el efecto instalado si sube `ids::EFFECT_VERSION`.

use std::path::{Path, PathBuf};

/// Código del que sale la DLL (sin el ayudante).
fn sources() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files: Vec<PathBuf> = ["src", "../apo/src"]
        .iter()
        .flat_map(|dir| std::fs::read_dir(root.join(dir)).unwrap())
        .map(|entry| entry.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "rs"))
        .collect();
    files.sort_by_key(|p| p.file_name().map(std::ffi::OsStr::to_owned));
    files
}

/// FNV-1a de todo el código, sin los `\r` (Git puede cambiarlos).
fn fingerprint() -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for file in sources() {
        for byte in std::fs::read(file).unwrap() {
            if byte != b'\r' {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
            }
        }
    }
    format!("{hash:016x}")
}

#[test]
fn la_huella_del_efecto_esta_al_dia() {
    let saved = include_str!("../../huella-efecto.txt").trim();
    let now = fingerprint();
    assert_eq!(
        saved, now,
        "cambió el código del efecto. Si cambia cómo suena o arregla algo, sube \
         `EFFECT_VERSION` en voz/dsp/src/ids.rs (Mixer pedirá actualizarlo); \
         después (y recalculando) escribe la huella nueva en voz/huella-efecto.txt"
    );
}
