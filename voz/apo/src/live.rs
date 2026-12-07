//! Ajustes en vivo: Mixer los cambia en el registro y el efecto los toma
//! sin reiniciar nada.
//!
//! Un hilo del efecto (uno por proceso, fuera del tiempo real) lee el
//! registro cada poco y deja los ajustes de cada efecto vivo en un atómico;
//! `APOProcess` solo lee ese atómico. Leer unos DWORD cada 200 ms no cuesta
//! nada y evita esperar notificaciones del registro (que piden `unsafe`).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Once, Weak};
use std::time::Duration;

use voz_dsp::{Settings, ids};

const POLL: Duration = Duration::from_millis(200);

/// Los ajustes de un efecto (uno por micrófono y flujo).
pub struct Live {
    /// GUID del micrófono, si Windows lo dijo; sin él valen los generales.
    mic: Option<String>,
    bits: AtomicU64,
}

impl Live {
    /// Lee los ajustes ya y se apunta para recibir los cambios.
    pub fn new(mic: Option<String>) -> Arc<Self> {
        let bits = read(mic.as_deref()).pack();
        let live = Arc::new(Self {
            mic,
            bits: AtomicU64::new(bits),
        });
        watch(&live);
        live
    }

    pub fn mic(&self) -> Option<&str> {
        self.mic.as_deref()
    }

    /// Sin bloquear: para el tiempo real.
    pub fn get(&self) -> Settings {
        Settings::unpack(self.bits.load(Ordering::Relaxed))
    }
}

/// Deja constancia de que el efecto está procesando ese micrófono. Fuera
/// del tiempo real; si no se puede, no pasa nada.
pub fn mark_loaded(mic: Option<&str>) {
    const KEY_SET_VALUE: u32 = 0x0002;
    let Some(path) = mic.and_then(ids::mic_key) else {
        return;
    };
    let _ = windows_registry::LOCAL_MACHINE
        .options()
        .access(KEY_SET_VALUE)
        .open(path)
        .and_then(|key| key.set_u64(ids::LOADED_VALUE, ids::now_secs()));
}

/// Los del micrófono (`Micros\{guid}`) o, si no hay, los generales.
fn read(mic: Option<&str>) -> Settings {
    let hklm = windows_registry::LOCAL_MACHINE;
    let key = mic
        .and_then(ids::mic_key)
        .and_then(|path| hklm.open(path).ok())
        .or_else(|| hklm.open(ids::SETTINGS_KEY).ok());
    match key {
        Some(key) => Settings::read(|name| key.get_u32(name).ok()),
        None => Settings::default(),
    }
}

static WATCHED: Mutex<Vec<Weak<Live>>> = Mutex::new(Vec::new());
static START: Once = Once::new();

fn watch(live: &Arc<Live>) {
    if let Ok(mut list) = WATCHED.lock() {
        list.retain(|w| w.strong_count() > 0);
        list.push(Arc::downgrade(live));
    }
    START.call_once(|| {
        // Si no se puede crear el hilo, los ajustes se quedan como se
        // leyeron al empezar: el efecto sigue funcionando.
        let _ = std::thread::Builder::new()
            .name("mixer-voz-ajustes".into())
            .stack_size(64 * 1024)
            .spawn(poll);
    });
}

fn poll() {
    loop {
        std::thread::sleep(POLL);
        let _ = std::panic::catch_unwind(|| {
            // Se copia la lista para no leer el registro con el candado puesto.
            let alive: Vec<Arc<Live>> = match WATCHED.lock() {
                Ok(mut list) => {
                    list.retain(|w| w.strong_count() > 0);
                    list.iter().filter_map(Weak::upgrade).collect()
                }
                Err(_) => return,
            };
            for live in alive {
                let bits = read(live.mic()).pack();
                live.bits.store(bits, Ordering::Relaxed);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_microfono_raro_usa_los_ajustes_generales() {
        // Sin clave propia (o con un GUID inválido) no falla: lee los
        // generales o los de siempre.
        let live = Live::new(Some("no-es-un-guid".into()));
        let s = live.get();
        assert_eq!(s, s.clamped());
    }
}
