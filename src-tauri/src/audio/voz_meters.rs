//! Lectura de los medidores de "Mejorar voz": la memoria compartida que el
//! efecto crea en el motor de audio mientras Mixer mira. Mixer solo puede
//! leerla (así la creó el efecto) y desconfía de lo que trae: el protocolo
//! acota cada número (`voz_dsp::meter::share`).

use std::sync::atomic::AtomicU32;

use voz_dsp::Meters;
use voz_dsp::meter::share;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Memory::{
    FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile,
};
use windows::core::HSTRING;

/// La memoria de los medidores de un micrófono, abierta para leer.
pub struct MeterView {
    handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
}

// SAFETY: el handle y la vista son del proceso, no del hilo, y la vista
// solo se lee con atómicos.
unsafe impl Send for MeterView {}

impl MeterView {
    /// `None` si el efecto todavía no la creó (o Windows no deja abrirla).
    pub fn open(name: &str) -> Option<Self> {
        // SAFETY: el nombre vive durante la llamada; solo lectura.
        let handle = unsafe { OpenFileMappingW(FILE_MAP_READ.0, false, &HSTRING::from(name)) }.ok()?;
        // SAFETY: `handle` es una sección válida; se pide solo lo que mide
        // el protocolo (el efecto la crea de ese tamaño).
        let view = unsafe { MapViewOfFile(handle, FILE_MAP_READ, 0, 0, share::BYTES) };
        if view.Value.is_null() {
            // SAFETY: handle propio, cerrado una vez.
            let _ = unsafe { CloseHandle(handle) };
            return None;
        }
        Some(Self { handle, view })
    }

    /// Últimas medidas y su número de serie.
    pub fn read(&self) -> Option<(u32, Meters)> {
        // SAFETY: la vista mide `share::BYTES` (= `LEN` palabras), está
        // alineada a una página y vive tanto como `self`. AtomicU32 tiene
        // la forma de u32 y todo acceso a esta memoria es atómico.
        let slots = unsafe {
            std::slice::from_raw_parts(self.view.Value as *const AtomicU32, share::LEN)
        };
        share::read(slots)
    }
}

impl Drop for MeterView {
    fn drop(&mut self) {
        // SAFETY: vista y handle propios, liberados una vez.
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.handle);
        }
    }
}
