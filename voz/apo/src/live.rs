//! Ajustes en vivo: Mixer los cambia en el registro y el efecto los toma
//! sin reiniciar nada.
//!
//! Un hilo del efecto (uno por proceso, fuera del tiempo real) lee el
//! registro cada poco y, si algo cambió, guarda los ajustes nuevos y sube un
//! número de versión. `APOProcess` mira ese número (un atómico) y solo
//! copia los ajustes cuando cambió, con `try_lock`: nunca espera; si están
//! ocupados, los toma en el bloque siguiente. Leer unas decenas de DWORD
//! cada 200 ms no cuesta nada y evita esperar notificaciones del registro
//! (que piden `unsafe`).
//!
//! Medidores: el mismo hilo mira si Mixer tiene el panel abierto (el valor
//! `Mirando`, renovado cada pocos segundos). Solo entonces crea la memoria
//! compartida y el tiempo real calcula y publica medidas.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Once, OnceLock, Weak};
use std::time::Duration;

use voz_dsp::{Meters, Settings, ids};

use crate::Section;

const POLL: Duration = Duration::from_millis(200);

/// Los ajustes de un efecto (uno por micrófono y flujo).
pub struct Live {
    /// GUID del micrófono, si Windows lo dijo; sin él valen los generales.
    mic: Option<String>,
    version: AtomicU64,
    settings: Mutex<Settings>,
    /// Mixer está mirando los medidores.
    watching: AtomicBool,
    /// Memoria de los medidores (se crea la primera vez que Mixer mira).
    share: OnceLock<Arc<Section>>,
}

impl Live {
    /// Lee los ajustes ya y se apunta para recibir los cambios.
    pub fn new(mic: Option<String>) -> Arc<Self> {
        let settings = read(mic.as_deref()).0;
        let live = Arc::new(Self {
            mic,
            version: AtomicU64::new(1),
            settings: Mutex::new(settings),
            watching: AtomicBool::new(false),
            share: OnceLock::new(),
        });
        watch(&live);
        live
    }

    pub fn mic(&self) -> Option<&str> {
        self.mic.as_deref()
    }

    /// Los ajustes de ahora (puede esperar: fuera del tiempo real).
    pub fn get(&self) -> Settings {
        *self.settings.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Para el tiempo real: los ajustes, solo si cambiaron desde la versión
    /// `seen` (que se actualiza). Nunca espera.
    pub fn changed(&self, seen: &mut u64) -> Option<Settings> {
        let version = self.version.load(Ordering::Acquire);
        if version == *seen {
            return None;
        }
        let settings = *self.settings.try_lock().ok()?;
        *seen = version;
        Some(settings)
    }

    /// Versión actual, para empezar a mirar cambios desde aquí.
    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Acquire)
    }

    /// Para el tiempo real: ¿hay que medir?
    pub fn watching(&self) -> bool {
        self.watching.load(Ordering::Relaxed) && self.share.get().is_some()
    }

    /// Para el tiempo real: publica unas medidas (nunca espera).
    pub fn publish(&self, meters: &Meters) {
        if let Some(share) = self.share.get() {
            share.publish(meters);
        }
    }

    /// Fuera del tiempo real: lo que dice el registro.
    fn refresh(&self) {
        let (settings, watching) = read(self.mic());
        self.store(settings);
        if watching != self.watching.load(Ordering::Relaxed) {
            crate::diag(&format!("medidores: mirando={watching} micro={:?}", self.mic()));
        }
        if watching
            && self.share.get().is_none()
            && let Some(share) = self.mic().and_then(section)
        {
            let _ = self.share.set(share);
        }
        self.watching.store(watching, Ordering::Relaxed);
    }

    fn store(&self, settings: Settings) {
        let Ok(mut current) = self.settings.lock() else {
            return;
        };
        if *current != settings {
            *current = settings;
            self.version.fetch_add(1, Ordering::Release);
        }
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

/// Los ajustes del micrófono (`Micros\{guid}`) o, si no hay, los
/// generales; y si Mixer está mirando sus medidores.
fn read(mic: Option<&str>) -> (Settings, bool) {
    let hklm = windows_registry::LOCAL_MACHINE;
    let own = mic
        .and_then(ids::mic_key)
        .and_then(|path| hklm.open(path).ok());
    let watching = own
        .as_ref()
        .and_then(|key| key.get_u64(ids::WATCHING_VALUE).ok())
        .is_some_and(|at| {
            let now = ids::now_secs();
            at <= now + 60 && now.saturating_sub(at) <= ids::WATCHING_SECS
        });
    let key = own.or_else(|| hklm.open(ids::SETTINGS_KEY).ok());
    let settings = match key {
        Some(key) => Settings::read(|name| key.get_u32(name).ok()),
        None => Settings::default(),
    };
    (settings, watching)
}

/// La memoria de los medidores de un micrófono, compartida por los
/// efectos de este proceso que lo procesan.
fn section(mic: &str) -> Option<Arc<Section>> {
    static SECTIONS: Mutex<Vec<(String, Weak<Section>)>> = Mutex::new(Vec::new());
    let mut list = SECTIONS.lock().ok()?;
    list.retain(|(_, w)| w.strong_count() > 0);
    if let Some(found) = list.iter().find(|(m, _)| m == mic).and_then(|(_, w)| w.upgrade()) {
        return Some(found);
    }
    let name = ids::share_name(mic)?;
    let made = Section::create(&name);
    crate::diag(&format!("medidores: {name} creada={}", made.is_some()));
    let made = Arc::new(made?);
    list.push((mic.to_string(), Arc::downgrade(&made)));
    Some(made)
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
                live.refresh();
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

    #[test]
    fn el_tiempo_real_solo_copia_lo_que_cambia() {
        let live = Live::new(None);
        let mut seen = live.version();
        assert_eq!(live.changed(&mut seen), None);
        let mut other = live.get();
        other.noise = if other.noise == 10 { 20 } else { 10 };
        live.store(other);
        assert_eq!(live.changed(&mut seen), Some(other));
        assert_eq!(live.changed(&mut seen), None, "ya la tenía");
        // Guardar lo mismo no cambia la versión.
        live.store(other);
        assert_eq!(live.changed(&mut seen), None);
        // Ocupado: no espera, lo toma la próxima vez.
        live.store(Settings::default());
        let guard = live.settings.lock().unwrap();
        assert_eq!(live.changed(&mut seen), None);
        drop(guard);
        assert_eq!(live.changed(&mut seen), Some(Settings::default()));
    }
}
