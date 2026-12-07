//! Mete la DLL del efecto dentro del ayudante y endurece cómo carga DLLs.
//!
//! - La DLL (`mixer_voz.dll`, compilada antes en el mismo perfil) va dentro
//!   del ejecutable: así no hay un archivo suelto que otro programa pueda
//!   cambiar antes de que el ayudante, ya como administrador, la copie a
//!   Program Files. Sin ella, en desarrollo el ayudante compila igual pero
//!   se niega a instalar; en `release` es un error.
//! - `/DEPENDENTLOADFLAG:0x800`: las DLL que importa el ayudante se buscan
//!   solo en System32, nunca en su carpeta (que, con Mixer instalado para el
//!   usuario, cualquier programa del usuario puede escribir).
//!
//! Si la DLL es más vieja que el código del efecto, en `release` es un error.
//!
//! Orden: `cargo build --release -p mixer-voz` y después
//! `cargo build --release -p mixer-voz-setup` (lo hace `npm run build:voz`).

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Lo que compone la DLL: si algo de aquí es más nuevo que ella, está vieja.
const EFFECT_SOURCES: [&str; 4] = ["../apo/src", "../apo/Cargo.toml", "../dsp/src", "../dsp/Cargo.toml"];

/// Fecha más reciente de un archivo o de lo que haya dentro de una carpeta.
fn newest(path: &Path) -> Option<SystemTime> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.is_file() {
        return meta.modified().ok();
    }
    std::fs::read_dir(path)
        .ok()?
        .flatten()
        .filter_map(|e| newest(&e.path()))
        .max()
}

fn main() {
    let profile = std::env::var("PROFILE").unwrap_or_default();
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    // OUT_DIR = target/<perfil>/build/<crate…>/out: lo compilado del perfil
    // está junto a esa carpeta `build`.
    let target_dir = out
        .ancestors()
        .find(|p| p.file_name().is_some_and(|n| n == "build"))
        .and_then(|p| p.parent())
        .map(PathBuf::from)
        .expect("carpeta target");
    let dll = target_dir.join("mixer_voz.dll");
    println!("cargo:rerun-if-changed={}", dll.display());
    for src in EFFECT_SOURCES {
        println!("cargo:rerun-if-changed={src}");
    }
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");

    let bytes = std::fs::read(&dll).unwrap_or_default();
    if bytes.is_empty() && profile == "release" {
        panic!(
            "falta {}: compila antes el efecto (cargo build --release -p mixer-voz)",
            dll.display()
        );
    }
    // Cargo no sabe que el ayudante depende de la DLL: si se compiló el
    // espacio de trabajo entero, puede que esta sea la de antes.
    let dll_time = std::fs::metadata(&dll).and_then(|m| m.modified()).ok();
    let sources = EFFECT_SOURCES.iter().filter_map(|s| newest(Path::new(s))).max();
    if let (Some(dll_time), Some(sources)) = (dll_time, sources)
        && sources > dll_time
    {
        let why = "la DLL es más vieja que el código del efecto: compila antes mixer-voz (npm run build:voz)";
        if profile == "release" {
            panic!("{why}");
        }
        println!("cargo:warning={why}");
    }
    std::fs::write(out.join("mixer_voz.dll"), &bytes).expect("escribir la DLL embebida");
}
