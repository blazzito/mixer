//! Nombre del ejecutable a partir de un PID. Solo consulta la ruta de la imagen
//! con permisos mínimos (PROCESS_QUERY_LIMITED_INFORMATION): no lee memoria
//! ni se mete en el proceso.

use windows::Win32::Foundation::{CloseHandle, HANDLE, STILL_ACTIVE};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::core::PWSTR;

/// Handle de proceso que se cierra al soltarlo.
struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: el handle vino de OpenProcess con éxito y solo se cierra aquí.
        // Si CloseHandle fallara no hay nada útil que hacer; se ignora.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Nombre del ejecutable en minúsculas (p. ej. `spotify.exe`) de un proceso
/// que **sigue vivo**. `None` si ya terminó (aunque Windows conserve aún su
/// objeto de proceso) o si no deja consultarlo (procesos protegidos).
///
/// Comprobar que siga vivo evita tratar sesiones de apps cerradas como si
/// estuvieran abiertas y, si Windows reutiliza el PID, confundir procesos.
pub fn exe_name(pid: u32) -> Option<String> {
    exe_path(pid).and_then(|path| file_name_lower(&path))
}

/// Ruta completa del ejecutable de un proceso vivo (ver [`exe_name`]).
pub fn exe_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    // SAFETY: pedimos solo PROCESS_QUERY_LIMITED_INFORMATION, sin herencia del
    // handle; el handle resultante se cierra con `OwnedHandle`.
    let handle =
        OwnedHandle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?);

    let mut exit_code = 0u32;
    // SAFETY: `handle` es un handle de proceso válido con
    // PROCESS_QUERY_LIMITED_INFORMATION (suficiente para esta llamada) y
    // `exit_code` es un u32 escribible.
    unsafe { GetExitCodeProcess(handle.0, &mut exit_code) }.ok()?;
    if exit_code != STILL_ACTIVE.0 as u32 {
        return None;
    }

    // 1024 cubre casi todo; si la ruta es más larga, se reintenta con el máximo
    // de Windows (32 767 caracteres).
    query_image_name(&handle, 1024).or_else(|| query_image_name(&handle, 32_768))
}

fn query_image_name(handle: &OwnedHandle, capacity: usize) -> Option<String> {
    let mut buf = vec![0u16; capacity];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` tiene `len` elementos u16 escribibles; Windows escribe a lo
    // sumo `len` caracteres y actualiza `len` con los escritos (sin el NUL).
    unsafe {
        QueryFullProcessImageNameW(
            handle.0,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    }
    .ok()?;

    Some(String::from_utf16_lossy(buf.get(..len as usize)?))
}

/// Última parte de una ruta de Windows, en minúsculas.
pub fn file_name_lower(path: &str) -> Option<String> {
    let name = path.rsplit(['\\', '/']).next()?.trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_lowercase())
    }
}

#[cfg(test)]
mod tests {
    use super::file_name_lower;

    #[test]
    fn extrae_nombre_en_minusculas() {
        assert_eq!(
            file_name_lower(r"C:\Users\x\AppData\Roaming\Spotify\Spotify.exe").as_deref(),
            Some("spotify.exe")
        );
        assert_eq!(file_name_lower("chrome.exe").as_deref(), Some("chrome.exe"));
        assert_eq!(file_name_lower(r"C:\dir\"), None);
    }

    #[test]
    fn pid_cero_no_tiene_nombre() {
        assert_eq!(super::exe_name(0), None);
    }
}
