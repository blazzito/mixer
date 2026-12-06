//! Registro mínimo en `%APPDATA%\Mixer\logs\` (hasta 5 archivos de 1 MB).
//!
//! Solo se escriben avisos y errores, con nombres de ejecutables y
//! dispositivos como mucho: nada de contenido de audio ni datos personales.
//! También instala un panic hook que deja constancia del fallo antes de cerrar.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// mixer.log + mixer.1.log … mixer.4.log = 5 archivos.
const ROTATED_FILES: u32 = 4;

static LOG_DIR: OnceLock<PathBuf> = OnceLock::new();
static WRITE_LOCK: Mutex<()> = Mutex::new(());

/// Fija la carpeta de logs. Si no se llama, los mensajes solo van a la consola
/// en compilaciones de desarrollo.
pub fn init(dir: PathBuf) {
    let _ = fs::create_dir_all(&dir);
    let _ = LOG_DIR.set(dir);
}

pub fn warn(message: &str) {
    write("WARN", message);
}

pub fn error(message: &str) {
    write("ERROR", message);
}

/// Escribe los pánicos en el log y luego deja actuar al hook por defecto.
pub fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        write("PANIC", &info.to_string());
        default_hook(info);
    }));
}

fn write(level: &str, message: &str) {
    #[cfg(debug_assertions)]
    eprintln!("[{level}] {message}");

    let Some(dir) = LOG_DIR.get() else {
        return;
    };
    // Un pánico con el candado tomado no debe impedir seguir registrando.
    let _guard = WRITE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);

    let path = dir.join("mixer.log");
    if fs::metadata(&path)
        .map(|m| m.len() >= MAX_FILE_BYTES)
        .unwrap_or(false)
    {
        rotate(dir);
    }
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Una sola línea por mensaje.
    let message = message.replace(['\r', '\n'], " ");
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "{secs} [{level}] {message}");
    }
}

fn rotate(dir: &std::path::Path) {
    let name = |n: u32| {
        if n == 0 {
            dir.join("mixer.log")
        } else {
            dir.join(format!("mixer.{n}.log"))
        }
    };
    let _ = fs::remove_file(name(ROTATED_FILES));
    for n in (0..ROTATED_FILES).rev() {
        let _ = fs::rename(name(n), name(n + 1));
    }
}
