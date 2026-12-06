//! Nombre legible e ícono de una app, leídos del archivo `.exe` (recursos de
//! versión e ícono). No se toca el proceso: solo se lee su archivo en disco.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HBITMAP, HDC,
};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::UI::Shell::ExtractIconExW;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};
use windows::core::{HSTRING, h};

use crate::encode;

/// Tamaño máximo de los recursos de versión que se aceptan (los normales ocupan pocos KB).
const MAX_VERSION_INFO: u32 = 1024 * 1024;
const MAX_NAME_CHARS: usize = 64;
const MAX_ICON_SIDE: i32 = 256;

/// "Descripción del archivo" del ejecutable (p. ej. "Spotify", "Google Chrome").
pub fn display_name(exe_path: &str) -> Option<String> {
    let path = HSTRING::from(exe_path);
    // SAFETY: `path` es un HSTRING terminado en NUL que vive toda la llamada.
    let size = unsafe { GetFileVersionInfoSizeW(&path, None) };
    if size == 0 || size > MAX_VERSION_INFO {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    // SAFETY: `data` tiene exactamente `size` bytes escribibles.
    unsafe { GetFileVersionInfoW(&path, None, size, data.as_mut_ptr().cast()) }.ok()?;

    // Idioma declarado por el archivo y, por si acaso, inglés con Unicode / ANSI.
    let mut languages = Vec::new();
    if let Some(bytes) = query(&mut data, h!("\\VarFileInfo\\Translation"), 1) {
        for pair in bytes.as_chunks::<4>().0.iter().take(4) {
            languages.push((
                u16::from_le_bytes([pair[0], pair[1]]),
                u16::from_le_bytes([pair[2], pair[3]]),
            ));
        }
    }
    languages.extend([(0x0409, 0x04B0), (0x0409, 0x04E4)]);

    for (lang, codepage) in languages {
        let key = HSTRING::from(format!(
            "\\StringFileInfo\\{lang:04x}{codepage:04x}\\FileDescription"
        ));
        let Some(bytes) = query(&mut data, &key, 2) else {
            continue;
        };
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .take_while(|&u| u != 0)
            .collect();
        let name = String::from_utf16_lossy(&units);
        let name = name.trim();
        if !name.is_empty() && !name.chars().any(char::is_control) {
            return Some(name.chars().take(MAX_NAME_CHARS).collect());
        }
    }
    None
}

/// Busca `key` en el bloque de versión y devuelve los bytes del valor,
/// comprobando que estén dentro de `data`. `unit` = bytes por unidad de la
/// longitud que da Windows (1 para valores binarios, 2 para cadenas UTF-16).
///
/// Pide `&mut` porque, con recursos antiguos (ANSI), VerQueryValueW convierte
/// las cadenas a UTF-16 escribiendo en el espacio libre al final del bloque.
fn query<'a>(data: &'a mut [u8], key: &HSTRING, unit: usize) -> Option<&'a [u8]> {
    let mut value: *mut c_void = ptr::null_mut();
    let mut len: u32 = 0;
    let block = data.as_mut_ptr();
    // SAFETY: `block` apunta al bloque completo que llenó GetFileVersionInfoW
    // (del tamaño que dio GetFileVersionInfoSizeW, que incluye el espacio para
    // esas conversiones) y lo tenemos prestado en exclusiva; `key` es un
    // HSTRING terminado en NUL. Además escribe en `value` y `len`.
    let found = unsafe { VerQueryValueW(block.cast_const().cast(), key, &mut value, &mut len) };
    if !found.as_bool() || value.is_null() {
        return None;
    }
    // No se desreferencia `value`: se convierte en un rango de `data` y se
    // recorta al final del bloque, así nunca se lee fuera de él.
    let start = (value as usize).checked_sub(block as usize)?;
    let wanted = (len as usize).saturating_mul(unit);
    let end = start.saturating_add(wanted).min(data.len());
    data.get(start..end)
}

/// Ícono grande (32×32 normalmente) del ejecutable como PNG.
pub fn icon_png(exe_path: &str) -> Option<(u32, u32, Vec<u8>)> {
    let path = HSTRING::from(exe_path);
    let mut large = HICON::default();
    // SAFETY: pedimos un solo ícono grande en `large`; `path` vive toda la llamada.
    let count = unsafe { ExtractIconExW(&path, 0, Some(&mut large), None, 1) };
    if count == 0 || large.is_invalid() {
        return None;
    }
    let icon = OwnedIcon(large);

    let mut info = ICONINFO::default();
    // SAFETY: `icon.0` es un HICON válido y `info` es escribible. Los mapas de
    // bits que devuelve pasan a ser nuestros y se liberan con `OwnedBitmap`.
    unsafe { GetIconInfo(icon.0, &mut info) }.ok()?;
    let color = OwnedBitmap(info.hbmColor);
    let mask = OwnedBitmap(info.hbmMask);
    if color.0.is_invalid() {
        return None; // íconos monocromos: no vale la pena
    }

    let mut bitmap = BITMAP::default();
    // SAFETY: `color.0` es un HBITMAP válido y `bitmap` tiene el tamaño indicado.
    let written = unsafe {
        GetObjectW(
            color.0.into(),
            size_of::<BITMAP>() as i32,
            Some(ptr::from_mut(&mut bitmap).cast()),
        )
    };
    let (width, height) = (bitmap.bmWidth, bitmap.bmHeight);
    if written == 0
        || !(1..=MAX_ICON_SIDE).contains(&width)
        || !(1..=MAX_ICON_SIDE).contains(&height)
    {
        return None;
    }

    // SAFETY: crear un DC de memoria compatible con la pantalla no tiene
    // precondiciones; se libera con `OwnedDc`.
    let dc = OwnedDc(unsafe { CreateCompatibleDC(None) });
    if dc.0.is_invalid() {
        return None;
    }
    let mut bgra = read_pixels(&dc, color.0, width, height)?;

    // Íconos antiguos sin canal alfa: la transparencia viene de la máscara.
    if bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        let mask_pixels = if mask.0.is_invalid() {
            None
        } else {
            read_pixels(&dc, mask.0, width, height)
        };
        for (i, px) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let transparent = mask_pixels
                .as_ref()
                .is_some_and(|m| m.get(i * 4).copied().unwrap_or(0) != 0);
            px[3] = if transparent { 0 } else { 255 };
        }
    }

    // BGRA -> RGBA
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let (w, h) = (width as u32, height as u32);
    encode::png_rgba(w, h, &bgra).map(|png| (w, h, png))
}

/// Lee un mapa de bits como 32 bits por píxel, de arriba abajo.
fn read_pixels(dc: &OwnedDc, bitmap: HBITMAP, width: i32, height: i32) -> Option<Vec<u8>> {
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // negativo = de arriba abajo
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; (width as usize) * (height as usize) * 4];
    // SAFETY: `pixels` tiene ancho × alto × 4 bytes, justo lo que GetDIBits
    // escribe con 32 bpp y `height` líneas; `info` describe ese formato.
    let lines = unsafe {
        GetDIBits(
            dc.0,
            bitmap,
            0,
            height as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        )
    };
    (lines == height).then_some(pixels)
}

struct OwnedIcon(HICON);

impl Drop for OwnedIcon {
    fn drop(&mut self) {
        // SAFETY: el ícono vino de ExtractIconExW y solo se destruye aquí.
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

struct OwnedBitmap(HBITMAP);

impl Drop for OwnedBitmap {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: GetIconInfo nos entregó este mapa de bits; se libera una vez.
            let _ = unsafe { DeleteObject(self.0.into()) };
        }
    }
}

struct OwnedDc(HDC);

impl Drop for OwnedDc {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: el DC vino de CreateCompatibleDC y se libera una vez.
            let _ = unsafe { DeleteDC(self.0) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPLORER: &str = r"C:\Windows\explorer.exe";

    #[test]
    fn lee_nombre_e_icono_de_un_exe_real() {
        let name = display_name(EXPLORER).unwrap();
        assert!(!name.is_empty());
        let (w, h, png) = icon_png(EXPLORER).unwrap();
        assert!(w > 0 && h > 0);
        assert!(png.starts_with(b"\x89PNG"));
    }

    #[test]
    fn archivo_inexistente_no_falla() {
        assert_eq!(display_name(r"C:\no\existe.exe"), None);
        assert!(icon_png(r"C:\no\existe.exe").is_none());
    }
}
