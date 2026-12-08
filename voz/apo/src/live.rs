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
//! Sirve a los dos efectos: [`Settings`] de un micrófono (Mejorar voz) y
//! [`SoundSettings`] de una salida (Mejorar sonido), cada uno con su clave.
//!
//! Medidores: el mismo hilo mira si Mixer tiene el panel abierto (el valor
//! `Mirando`, renovado cada pocos segundos). Solo entonces crea la memoria
//! compartida y el tiempo real calcula y publica medidas.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Once, OnceLock, Weak};
use std::time::Duration;

use voz_dsp::{Meters, Settings, SoundSettings, ids};

use crate::Section;

const POLL: Duration = Duration::from_millis(200);

/// Los ajustes de un tipo de efecto: dónde están y cómo se leen.
pub trait Source: Copy + PartialEq + Default + Send + 'static {
    /// Clave propia del dispositivo (`{guid}`) en HKLM.
    fn key(endpoint: &str) -> Option<String>;
    /// Clave general si el dispositivo no tiene la suya.
    fn general_key() -> Option<&'static str>;
    fn parse(read: impl Fn(&str) -> Option<u32>) -> Self;
    /// Nombre de la memoria compartida de los medidores.
    fn share_name(endpoint: &str) -> Option<String>;
}

impl Source for Settings {
    fn key(endpoint: &str) -> Option<String> {
        ids::mic_key(endpoint)
    }
    fn general_key() -> Option<&'static str> {
        Some(ids::SETTINGS_KEY)
    }
    fn parse(read: impl Fn(&str) -> Option<u32>) -> Self {
        Settings::read(read)
    }
    fn share_name(endpoint: &str) -> Option<String> {
        ids::share_name(endpoint)
    }
}

impl Source for SoundSettings {
    fn key(endpoint: &str) -> Option<String> {
        ids::output_key(endpoint)
    }
    fn general_key() -> Option<&'static str> {
        None
    }
    fn parse(read: impl Fn(&str) -> Option<u32>) -> Self {
        SoundSettings::read(read)
    }
    fn share_name(endpoint: &str) -> Option<String> {
        ids::sound_share_name(endpoint)
    }
}

/// Los ajustes de un efecto (uno por dispositivo y flujo).
pub struct Live<S: Source> {
    /// GUID del dispositivo, si Windows lo dijo; sin él valen los generales.
    endpoint: Option<String>,
    version: AtomicU64,
    settings: Mutex<S>,
    /// Mixer está mirando los medidores.
    watching: AtomicBool,
    /// Memoria de los medidores (se crea la primera vez que Mixer mira).
    share: OnceLock<Arc<Section>>,
}

impl<S: Source> Live<S> {
    /// Lee los ajustes ya y se apunta para recibir los cambios.
    pub fn new(endpoint: Option<String>) -> Arc<Self> {
        let settings = read::<S>(endpoint.as_deref()).0;
        let live = Arc::new(Self {
            endpoint,
            version: AtomicU64::new(1),
            settings: Mutex::new(settings),
            watching: AtomicBool::new(false),
            share: OnceLock::new(),
        });
        let weak: Weak<dyn Refresh> = Arc::downgrade(&live) as Weak<dyn Refresh>;
        watch(weak);
        live
    }

    /// Los ajustes de ahora (puede esperar: fuera del tiempo real).
    pub fn get(&self) -> S {
        *self.settings.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Para el tiempo real: los ajustes, solo si cambiaron desde la versión
    /// `seen` (que se actualiza). Nunca espera.
    pub fn changed(&self, seen: &mut u64) -> Option<S> {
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

    /// Deja constancia de que el efecto está procesando este dispositivo
    /// (el ayudante lo mira al instalar). Fuera del tiempo real; si no se
    /// puede, no pasa nada.
    pub fn mark_loaded(&self) {
        const KEY_SET_VALUE: u32 = 0x0002;
        let Some(path) = self.endpoint.as_deref().and_then(S::key) else {
            return;
        };
        let _ = windows_registry::LOCAL_MACHINE
            .options()
            .access(KEY_SET_VALUE)
            .open(path)
            .and_then(|key| key.set_u64(ids::LOADED_VALUE, ids::now_secs()));
    }

    fn store(&self, settings: S) {
        let Ok(mut current) = self.settings.lock() else {
            return;
        };
        if *current != settings {
            *current = settings;
            self.version.fetch_add(1, Ordering::Release);
        }
    }
}

/// Lo que hace el hilo con cada efecto vivo.
trait Refresh: Send + Sync {
    /// Fuera del tiempo real: lo que dice el registro.
    fn refresh(&self);
}

impl<S: Source> Refresh for Live<S>
where
    Live<S>: Send + Sync,
{
    fn refresh(&self) {
        let (settings, watching) = read::<S>(self.endpoint.as_deref());
        self.store(settings);
        if watching
            && self.share.get().is_none()
            && let Some(share) = self
                .endpoint
                .as_deref()
                .and_then(S::share_name)
                .and_then(|name| section(&name))
        {
            let _ = self.share.set(share);
        }
        self.watching.store(watching, Ordering::Relaxed);
    }
}

/// Los ajustes del dispositivo (su clave) o, si no hay, los generales; y si
/// Mixer está mirando sus medidores.
fn read<S: Source>(endpoint: Option<&str>) -> (S, bool) {
    let hklm = windows_registry::LOCAL_MACHINE;
    let own = endpoint
        .and_then(S::key)
        .and_then(|path| hklm.open(path).ok());
    let watching = own
        .as_ref()
        .and_then(|key| key.get_u64(ids::WATCHING_VALUE).ok())
        .is_some_and(|at| {
            let now = ids::now_secs();
            at <= now + 60 && now.saturating_sub(at) <= ids::WATCHING_SECS
        });
    let key = own.or_else(|| S::general_key().and_then(|k| hklm.open(k).ok()));
    let settings = match key {
        Some(key) => S::parse(|name| key.get_u32(name).ok()),
        None => S::default(),
    };
    (settings, watching)
}

/// La memoria de los medidores con ese nombre, compartida por los efectos
/// de este proceso que procesan el mismo dispositivo.
fn section(name: &str) -> Option<Arc<Section>> {
    static SECTIONS: Mutex<Vec<(String, Weak<Section>)>> = Mutex::new(Vec::new());
    let mut list = SECTIONS.lock().ok()?;
    list.retain(|(_, w)| w.strong_count() > 0);
    if let Some(found) = list
        .iter()
        .find(|(n, _)| n == name)
        .and_then(|(_, w)| w.upgrade())
    {
        return Some(found);
    }
    let made = Arc::new(Section::create(name)?);
    list.push((name.to_string(), Arc::downgrade(&made)));
    Some(made)
}

static WATCHED: Mutex<Vec<Weak<dyn Refresh>>> = Mutex::new(Vec::new());
static START: Once = Once::new();

fn watch(live: Weak<dyn Refresh>) {
    if let Ok(mut list) = WATCHED.lock() {
        list.retain(|w| w.strong_count() > 0);
        list.push(live);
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
            let alive: Vec<Arc<dyn Refresh>> = match WATCHED.lock() {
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
    fn un_dispositivo_raro_usa_los_ajustes_generales() {
        // Sin clave propia (o con un GUID inválido) no falla: lee los
        // generales o los de siempre.
        let live = Live::<Settings>::new(Some("no-es-un-guid".into()));
        let s = live.get();
        assert_eq!(s, s.clamped());
        let sound = Live::<SoundSettings>::new(Some("no-es-un-guid".into()));
        assert_eq!(sound.get(), SoundSettings::default());
    }

    #[test]
    fn el_tiempo_real_solo_copia_lo_que_cambia() {
        let live = Live::<Settings>::new(None);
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
