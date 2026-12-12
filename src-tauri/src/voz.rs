//! "Mejorar voz": el estado del efecto en cada micrófono y su interruptor.
//!
//! El efecto (una DLL que carga el motor de audio de Windows) lo instala el
//! ayudante `mixer-voz-setup.exe`, lo único que pide administrador. Después,
//! Mixer solo cambia sus ajustes en `HKLM\SOFTWARE\Mixer\Voz\Micros\{guid}`,
//! una clave en la que el ayudante dejó que los usuarios cambien valores; el
//! efecto los lee en vivo y los acota.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use voz_dsp::ids;
use voz_dsp::settings::{BANDS, Band, Block};
use voz_dsp::{Settings, Shape};
use windows_registry::LOCAL_MACHINE;
use crate::{tr, trf};

const CAPTURE: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Capture";
/// Donde el ayudante pone el efecto (moderno, clásico o en lista).
const FX_SLOTS: [&str; 3] = [
    "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},5",
    "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},1",
    "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},13",
];
const SETUP_EXE: &str = "mixer-voz-setup.exe";
const KEY_QUERY_VALUE: u32 = 0x0001;
const KEY_SET_VALUE: u32 = 0x0002;

/// Código de salida del ayudante cuando Windows no cargó el efecto.
pub const SETUP_NOT_LOADED: u32 = 2;
/// Código de salida del ayudante: el micrófono ya tiene un efecto del
/// fabricante y no se tocó.
pub const SETUP_VENDOR_EFFECT: u32 = 3;

/// Lo que ve la interfaz.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum VozState {
    /// Falta el ayudante (no se puede instalar desde aquí).
    Unavailable,
    /// No está en este micrófono.
    NotInstalled,
    On,
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VozView {
    pub state: VozState,
    /// Sus ajustes si está instalado (para el resumen de la tarjeta).
    pub settings: Option<VozSettings>,
    /// Sin instalar: lo que Windows tiene puesto en el micrófono que puede
    /// impedir el efecto. Si hace falta, el instalador lo cambia (con copia
    /// para dejarlo igual al quitarlo); se avisa antes de pedir permiso.
    pub windows_fx: Option<WindowsFx>,
}

/// Estado del efecto en el micrófono `endpoint_id`.
pub fn view(endpoint_id: &str) -> VozView {
    let settings = settings_key(endpoint_id)
        .filter(|_| installed(endpoint_id))
        .map(|key| voz_dsp::Settings::read(|name| key.get_u32(name).ok()));
    match settings {
        Some(s) => VozView {
            state: if s.enabled {
                VozState::On
            } else {
                VozState::Off
            },
            settings: Some(VozSettings::from(&s)),
            windows_fx: None,
        },
        None => VozView {
            state: if setup_exe().is_some() {
                VozState::NotInstalled
            } else {
                VozState::Unavailable
            },
            settings: None,
            windows_fx: windows_fx(endpoint_id),
        },
    }
}

/// Lo de Windows que puede impedir cargar el efecto en un micrófono.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WindowsFx {
    /// Una mejora elegida en "Mejoras de audio" (Voice Clarity): reemplaza
    /// los efectos del micrófono. Habría que quitarla.
    Enhancement,
    /// "Mejoras de audio: Desactivado": apaga todos los efectos. Habría que
    /// volver a encenderlos.
    EffectsOff,
}

/// Lo mismo que mira el ayudante antes de su paso 2.
fn windows_fx(endpoint_id: &str) -> Option<WindowsFx> {
    const DISABLE_SYSFX: &str = "{1da5d803-d492-4edd-8c23-e0c0ffee7f0e},5";
    const ENHANCEMENT: &str = "{c876062a-a276-4ed6-b15b-3962e69007f8},2";
    let guid = ids::mic_guid(endpoint_id)?;
    let base = format!(r"{CAPTURE}\{guid}");
    let sysfx_off = LOCAL_MACHINE
        .open(format!(r"{base}\FxProperties"))
        .is_ok_and(|fx| fx.get_u32(DISABLE_SYSFX).is_ok_and(|v| v != 0));
    let enhancement = LOCAL_MACHINE
        .open(format!(r"{base}\Properties"))
        .is_ok_and(|p| p.get_value(ENHANCEMENT).is_ok());
    if enhancement {
        Some(WindowsFx::Enhancement)
    } else if sysfx_off {
        Some(WindowsFx::EffectsOff)
    } else {
        None
    }
}

fn settings_key(endpoint_id: &str) -> Option<windows_registry::Key> {
    LOCAL_MACHINE.open(ids::mic_key(endpoint_id)?).ok()
}

/// ¿Tiene el micrófono el efecto puesto en sus `FxProperties`?
pub(crate) fn installed(endpoint_id: &str) -> bool {
    let Some(guid) = ids::mic_guid(endpoint_id) else {
        return false;
    };
    let Ok(fx) = LOCAL_MACHINE.open(format!(r"{CAPTURE}\{guid}\FxProperties")) else {
        return false;
    };
    FX_SLOTS.iter().any(|slot| {
        let single = fx.get_string(slot).ok().into_iter();
        let list = fx.get_multi_string(slot).unwrap_or_default().into_iter();
        single
            .chain(list)
            .any(|v| v.eq_ignore_ascii_case(ids::APO_CLSID))
    })
}

/// Enciende o apaga el efecto en ese micrófono (en vivo, sin administrador).
pub fn set_enabled(endpoint_id: &str, enabled: bool) -> Result<(), String> {
    if !installed(endpoint_id) {
        return Err(tr!(
            "Mejorar voz no está instalado en este micrófono",
            "Enhance voice isn't installed on this microphone"
        )
        .into());
    }
    let path = ids::mic_key(endpoint_id).ok_or("micrófono inválido")?;
    LOCAL_MACHINE
        .options()
        .access(KEY_QUERY_VALUE | KEY_SET_VALUE)
        .open(path)
        .and_then(|key| key.set_u32(ids::ACTIVE_VALUE, u32::from(enabled)))
        .map_err(|e| format!("no se pudo cambiar Mejorar voz: {e}"))
}

/// Huella SHA-256 del ayudante que trae esta versión (vacía en desarrollo).
const SETUP_SHA256: &str = env!("MIXER_VOZ_SETUP_SHA256");

/// El ayudante, comprobado y bloqueado contra escritura mientras viva.
pub struct VerifiedSetup {
    pub path: PathBuf,
    _lock: std::fs::File,
}

/// Mixer se instala para el usuario: cualquier programa suyo puede escribir
/// en su carpeta. Antes de pedir administrador para el ayudante se abre sin
/// dejar que nadie lo cambie (ni lo borre) y se comprueba que es el que trae
/// esta versión. Hay que mantener el resultado vivo hasta que termine.
pub fn verified_setup() -> Result<VerifiedSetup, String> {
    use std::io::Read;
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 0x1;

    let path = setup_exe().ok_or(tr!(
        "Falta el instalador de Mejorar voz.",
        "The Enhance voice installer is missing."
    ))?;
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&path)
        .map_err(|e| {
            trf!(
                "No se pudo abrir el instalador de Mejorar voz: {e}",
                "Couldn't open the Enhance voice installer: {e}"
            )
        })?;
    if !cfg!(debug_assertions) || !SETUP_SHA256.is_empty() {
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)
            .map_err(|e| {
                trf!(
                    "No se pudo leer el instalador de Mejorar voz: {e}",
                    "Couldn't read the Enhance voice installer: {e}"
                )
            })?;
        if !setup_matches(&bytes, SETUP_SHA256) {
            crate::logs::warn("Mejorar voz: el ayudante no coincide con el de esta versión");
            return Err(tr!(
                "El instalador de Mejorar voz no es el que trae Mixer. Vuelve a instalar Mixer.",
                "The Enhance voice installer isn't the one that comes with Mixer. Reinstall Mixer."
            )
            .into());
        }
    }
    Ok(VerifiedSetup { path, _lock: file })
}

fn setup_matches(bytes: &[u8], want: &str) -> bool {
    use sha2::{Digest, Sha256};
    let hash: String = Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    !want.is_empty() && hash == want
}

/// El ayudante: junto a Mixer, en `voz\`. En desarrollo, el que compila el
/// espacio de trabajo `voz/`.
pub fn setup_exe() -> Option<PathBuf> {
    // En desarrollo, primero el recién compilado: la copia que Tauri deja
    // junto al ejecutable de pruebas puede ser vieja.
    if cfg!(debug_assertions) {
        let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("voz")
            .join("target")
            .join("release")
            .join(SETUP_EXE);
        // Absoluta (CARGO_MANIFEST_DIR lo es); sin canonicalize, que
        // devolvería una ruta con el prefijo de rutas largas, que la ventana
        // de permisos muestra mal.
        if dev.is_file() {
            return Some(dev);
        }
    }
    let bundled = std::env::current_exe()
        .ok()?
        .parent()?
        .join("voz")
        .join(SETUP_EXE);
    bundled.is_file().then_some(bundled)
}

// --- Ajustes completos (panel) ---------------------------------------------------

/// Tipo de banda, como lo ve la interfaz.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShapeName {
    Peak,
    LowShelf,
    HighShelf,
    LowCut,
    HighCut,
}

impl From<Shape> for ShapeName {
    fn from(s: Shape) -> Self {
        match s {
            Shape::Peak => Self::Peak,
            Shape::LowShelf => Self::LowShelf,
            Shape::HighShelf => Self::HighShelf,
            Shape::LowCut => Self::LowCut,
            Shape::HighCut => Self::HighCut,
        }
    }
}

impl From<ShapeName> for Shape {
    fn from(s: ShapeName) -> Self {
        match s {
            ShapeName::Peak => Self::Peak,
            ShapeName::LowShelf => Self::LowShelf,
            ShapeName::HighShelf => Self::HighShelf,
            ShapeName::LowCut => Self::LowCut,
            ShapeName::HighCut => Self::HighCut,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BlockName {
    Gate,
    Eq,
    DeEsser,
    Level,
}

impl From<Block> for BlockName {
    fn from(b: Block) -> Self {
        match b {
            Block::Gate => Self::Gate,
            Block::Eq => Self::Eq,
            Block::DeEsser => Self::DeEsser,
            Block::Level => Self::Level,
        }
    }
}

impl From<BlockName> for Block {
    fn from(b: BlockName) -> Self {
        match b {
            BlockName::Gate => Self::Gate,
            BlockName::Eq => Self::Eq,
            BlockName::DeEsser => Self::DeEsser,
            BlockName::Level => Self::Level,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BandView {
    pub on: bool,
    pub shape: ShapeName,
    pub hz: u32,
    /// Décimas de dB.
    pub db: i32,
    /// Centésimas.
    pub q: u32,
}

impl From<&Band> for BandView {
    fn from(b: &Band) -> Self {
        Self {
            on: b.on,
            shape: b.shape.into(),
            hz: b.hz,
            db: b.db,
            q: b.q,
        }
    }
}

impl From<&BandView> for Band {
    fn from(b: &BandView) -> Self {
        Self {
            on: b.on,
            shape: b.shape.into(),
            hz: b.hz,
            db: b.db,
            q: b.q,
        }
    }
}

/// Como mucho tantos preajustes propios del ecualizador.
pub const MAX_PRESETS: usize = 20;
/// Largo máximo del nombre de un preajuste.
pub const MAX_PRESET_NAME: usize = 24;

/// Un preajuste propio del ecualizador (se guarda en la config de Mixer).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VozPreset {
    pub name: String,
    pub bands: Vec<BandView>,
}

/// Bandas que llegan de fuera, acotadas: exactamente 8 y cada valor en su
/// rango. `None` si no son 8.
pub fn clean_bands(bands: &[BandView]) -> Option<Vec<BandView>> {
    if bands.len() != BANDS {
        return None;
    }
    let mut s = Settings::default();
    for (slot, b) in s.bands.iter_mut().zip(bands) {
        *slot = Band::from(b);
    }
    Some(s.clamped().bands.iter().map(BandView::from).collect())
}

/// Todos los ajustes de "Mejorar voz" de un micrófono, para el panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VozSettings {
    pub enabled: bool,
    pub high_pass: bool,
    pub cutoff_hz: u32,
    pub noise: u32,
    pub gate: bool,
    pub gate_db: u32,
    pub gate_open_ms: u32,
    pub gate_close_ms: u32,
    pub eq: bool,
    pub bands: Vec<BandView>,
    pub deess: bool,
    pub deess_amount: u32,
    pub level: bool,
    pub level_amount: u32,
    pub gain: bool,
    pub gain_auto: bool,
    pub gain_db: i32,
    pub gain_target: u32,
    pub order: Vec<BlockName>,
}

impl From<&Settings> for VozSettings {
    fn from(s: &Settings) -> Self {
        Self {
            enabled: s.enabled,
            high_pass: s.high_pass,
            cutoff_hz: s.cutoff_hz,
            noise: s.noise,
            gate: s.gate,
            gate_db: s.gate_db,
            gate_open_ms: s.gate_open_ms,
            gate_close_ms: s.gate_close_ms,
            eq: s.eq,
            bands: s
                .bands
                .iter()
                .map(|b| BandView {
                    on: b.on,
                    shape: b.shape.into(),
                    hz: b.hz,
                    db: b.db,
                    q: b.q,
                })
                .collect(),
            deess: s.deess,
            deess_amount: s.deess_amount,
            level: s.level,
            level_amount: s.level_amount,
            gain: s.gain,
            gain_auto: s.gain_auto,
            gain_db: s.gain_db,
            gain_target: s.gain_target,
            order: s.order.iter().map(|b| (*b).into()).collect(),
        }
    }
}

impl TryFrom<&VozSettings> for Settings {
    type Error = String;

    /// Valida la forma (8 bandas, los 4 bloques una vez cada uno) y acota
    /// los valores: lo que llega de la interfaz nunca se usa tal cual.
    fn try_from(v: &VozSettings) -> Result<Self, String> {
        let bands: [BandView; BANDS] = v
            .bands
            .clone()
            .try_into()
            .map_err(|_| format!("el ecualizador debe tener {BANDS} bandas"))?;
        let order: [BlockName; 4] = v
            .order
            .clone()
            .try_into()
            .map_err(|_| "el orden debe tener 4 bloques".to_string())?;
        let order = order.map(Block::from);
        let unique = Block::DEFAULT_ORDER
            .iter()
            .all(|b| order.iter().filter(|o| *o == b).count() == 1);
        if !unique {
            return Err("el orden debe tener cada bloque una vez".into());
        }
        Ok(Settings {
            enabled: v.enabled,
            high_pass: v.high_pass,
            cutoff_hz: v.cutoff_hz,
            noise: v.noise,
            gate: v.gate,
            gate_db: v.gate_db,
            gate_open_ms: v.gate_open_ms,
            gate_close_ms: v.gate_close_ms,
            eq: v.eq,
            bands: bands.map(|b| Band {
                on: b.on,
                shape: b.shape.into(),
                hz: b.hz,
                db: b.db,
                q: b.q,
            }),
            deess: v.deess,
            deess_amount: v.deess_amount,
            level: v.level,
            level_amount: v.level_amount,
            gain: v.gain,
            gain_auto: v.gain_auto,
            gain_db: v.gain_db,
            gain_target: v.gain_target,
            order,
        }
        .clamped())
    }
}

/// Los ajustes del micrófono (si tiene el efecto).
pub fn settings(endpoint_id: &str) -> Result<VozSettings, String> {
    if !installed(endpoint_id) {
        return Err(tr!(
            "Mejorar voz no está instalado en este micrófono",
            "Enhance voice isn't installed on this microphone"
        )
        .into());
    }
    let key = settings_key(endpoint_id).ok_or("no se pudieron leer los ajustes")?;
    Ok((&Settings::read(|name| key.get_u32(name).ok())).into())
}

/// Guarda los ajustes: solo escribe los valores que cambian (al arrastrar
/// un deslizador llegan muchas veces por segundo). El efecto los toma en
/// vivo.
pub fn set_settings(endpoint_id: &str, new: &VozSettings) -> Result<(), String> {
    let new = Settings::try_from(new)?;
    if !installed(endpoint_id) {
        return Err(tr!(
            "Mejorar voz no está instalado en este micrófono",
            "Enhance voice isn't installed on this microphone"
        )
        .into());
    }
    let path = ids::mic_key(endpoint_id).ok_or("micrófono inválido")?;
    let key = LOCAL_MACHINE
        .options()
        .access(KEY_QUERY_VALUE | KEY_SET_VALUE)
        .open(path)
        .map_err(|e| format!("no se pudieron abrir los ajustes: {e}"))?;
    let mut saved = BTreeMap::new();
    Settings::read(|name| key.get_u32(name).ok()).write(|name, value| {
        saved.insert(name.to_string(), value);
    });
    let mut failed = None;
    new.write(|name, value| {
        // También lo que falte en el registro (Settings::read lo rellenó
        // con lo de siempre): se escribe si no está.
        let stored = key.get_u32(name).ok();
        if (saved.get(name) != Some(&value) || stored.is_none())
            && let Err(e) = key.set_u32(name, value)
        {
            failed = Some(format!("no se pudo guardar {name}: {e}"));
        }
    });
    failed.map_or(Ok(()), Err)
}

// --- Medidores ---------------------------------------------------------------
//
// Mientras el panel está abierto, Mixer escribe cada poco `Mirando` (la hora)
// en la clave del micrófono. El efecto lo ve, crea la memoria compartida y
// publica medidas ~30 veces por segundo; aquí se leen. Al cerrar el panel se
// borra la hora y el efecto deja de medir en menos de un segundo.

/// Medidas para el panel (lo que publica el efecto, ya acotado).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MetersView {
    pub input_db: f32,
    pub output_db: f32,
    pub noise_removed_db: f32,
    pub gate_in_db: f32,
    pub gate_db: f32,
    pub deess_db: f32,
    pub level_db: f32,
    pub gain_db: f32,
    pub limiter_db: f32,
    /// dBFS en 64 bandas de 20 Hz a 20 kHz (escala logarítmica).
    pub spectrum: Vec<f32>,
}

impl From<&voz_dsp::Meters> for MetersView {
    fn from(m: &voz_dsp::Meters) -> Self {
        Self {
            input_db: m.input_db,
            output_db: m.output_db,
            noise_removed_db: m.noise_removed_db,
            gate_in_db: m.gate_in_db,
            gate_db: m.gate_db,
            deess_db: m.deess_db,
            level_db: m.level_db,
            gain_db: m.gain_db,
            limiter_db: m.limiter_db,
            spectrum: m.spectrum.to_vec(),
        }
    }
}

/// Lo que se está mirando: un micrófono (Mejorar voz) o una salida
/// (Mejorar sonido). Solo uno a la vez: un panel abierto.
struct Watch {
    endpoint: String,
    /// Clave de sus ajustes, donde va `Mirando`.
    key: String,
    /// Nombre de la memoria compartida de sus medidas.
    share: String,
    view: Option<crate::audio::voz_meters::MeterView>,
    tried: Instant,
    told: Instant,
    serial: u32,
    moved: Instant,
}

static WATCH: Mutex<Option<Watch>> = Mutex::new(None);

/// Cada cuánto se renueva `Mirando` (el efecto lo da por bueno 5 s).
const TELL_EVERY: Duration = Duration::from_secs(2);
/// Cada cuánto se reintenta abrir la memoria si aún no existe.
const RETRY_OPEN: Duration = Duration::from_millis(500);
/// Sin medidas nuevas en este rato, el micrófono no está procesando audio.
const STALE: Duration = Duration::from_millis(800);

/// Le dice al efecto que Mixer mira (o que dejó de mirar, con 0).
fn tell(key: &str, at: u64) -> Result<(), String> {
    LOCAL_MACHINE
        .options()
        .access(KEY_SET_VALUE)
        .open(key)
        .and_then(|key| key.set_u64(ids::WATCHING_VALUE, at))
        .map_err(|e| format!("no se pudo pedir los medidores: {e}"))
}

/// Las medidas de ahora del micrófono `endpoint_id`; `None` mientras no
/// lleguen (el efecto aún no vio el aviso, o nadie está usando el micro).
pub fn meters(endpoint_id: &str) -> Result<Option<MetersView>, String> {
    let key = ids::mic_key(endpoint_id).ok_or("micrófono inválido")?;
    let share = ids::share_name(endpoint_id).ok_or("micrófono inválido")?;
    watch_meters(endpoint_id, &key, &share, || {
        installed(endpoint_id)
            .then_some(())
            .ok_or_else(|| {
                tr!(
                    "Mejorar voz no está instalado en este micrófono",
                    "Enhance voice isn't installed on this microphone"
                )
                .to_string()
            })
    })
}

/// Pide y lee las medidas del efecto de `endpoint_id` (`key`: sus ajustes,
/// `share`: su memoria). `check` dice si el efecto está puesto; se mira al
/// empezar a mirar ese dispositivo.
pub(crate) fn watch_meters(
    endpoint_id: &str,
    key: &str,
    share: &str,
    check: impl FnOnce() -> Result<(), String>,
) -> Result<Option<MetersView>, String> {
    let now = Instant::now();
    let mut guard = WATCH.lock().map_err(|_| "medidores ocupados".to_string())?;
    if guard.as_ref().is_none_or(|w| w.endpoint != endpoint_id) {
        if let Some(old) = guard.take() {
            let _ = tell(&old.key, 0);
        }
        check()?;
        tell(key, ids::now_secs())?;
        *guard = Some(Watch {
            endpoint: endpoint_id.to_string(),
            key: key.to_string(),
            share: share.to_string(),
            view: None,
            tried: now.checked_sub(RETRY_OPEN).unwrap_or(now),
            told: now,
            serial: 0,
            moved: now,
        });
    }
    let Some(watch) = guard.as_mut() else {
        return Ok(None);
    };
    if now.duration_since(watch.told) >= TELL_EVERY {
        watch.told = now;
        tell(&watch.key, ids::now_secs())?;
    }
    if watch.view.is_none() && now.duration_since(watch.tried) >= RETRY_OPEN {
        watch.tried = now;
        watch.view = crate::audio::voz_meters::MeterView::open(&watch.share);
    }
    let Some((serial, m)) = watch.view.as_ref().and_then(|v| v.read()) else {
        return Ok(None);
    };
    if serial != watch.serial {
        watch.serial = serial;
        watch.moved = now;
    }
    if now.duration_since(watch.moved) > STALE {
        return Ok(None);
    }
    Ok(Some(MetersView::from(&m)))
}

/// El panel se cerró: el efecto deja de medir.
pub fn stop_meters() {
    let old = WATCH.lock().ok().and_then(|mut g| g.take());
    if let Some(old) = old {
        let _ = tell(&old.key, 0);
    }
}

/// Argumentos del ayudante para quitar el efecto de ese micrófono.
pub fn remove_args(endpoint_id: &str) -> Option<String> {
    Some(format!("quitar {}", ids::mic_guid(endpoint_id)?))
}

/// Argumentos del ayudante para instalar en ese micrófono. Solo un GUID
/// validado llega a la línea de órdenes.
pub fn install_args(endpoint_id: &str) -> Option<String> {
    Some(format!("instalar {}", ids::mic_guid(endpoint_id)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_ayudante_se_compara_por_su_huella() {
        // SHA-256 de "abc".
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(setup_matches(b"abc", abc));
        assert!(!setup_matches(b"abd", abc));
        assert!(!setup_matches(b"abc", ""), "sin huella nunca coincide");
    }

    #[test]
    fn solo_un_guid_llega_al_ayudante() {
        assert_eq!(
            install_args("{0.0.1.00000000}.{B2157144-bcaf-4a0c-83fd-931251a5f68d}").as_deref(),
            Some("instalar {b2157144-bcaf-4a0c-83fd-931251a5f68d}")
        );
        assert_eq!(install_args("{0.0.1.00000000}.{x} & calc"), None);
        assert_eq!(install_args("\" & calc"), None);
    }

    #[test]
    fn los_ajustes_van_y_vuelven_y_se_validan() {
        let mut s = Settings::default();
        s.bands[3].db = -45;
        s.order = [Block::Level, Block::Eq, Block::Gate, Block::DeEsser];
        let view = VozSettings::from(&s);
        assert_eq!(Settings::try_from(&view).unwrap(), s);

        let mut short = view.clone();
        short.bands.pop();
        assert!(Settings::try_from(&short).is_err());
        let mut repeated = view.clone();
        repeated.order = vec![BlockName::Gate; 4];
        assert!(Settings::try_from(&repeated).is_err());
        // Fuera de rango: se acota.
        let mut wild = view;
        wild.noise = 9_999;
        wild.bands[0].hz = 0;
        let fixed = Settings::try_from(&wild).unwrap();
        assert_eq!(fixed.noise, 100);
        assert_eq!(fixed.bands[0].hz, voz_dsp::settings::BAND_HZ.0);
    }

    #[test]
    fn un_microfono_raro_no_tiene_el_efecto() {
        assert!(!installed("no-es-un-id"));
        assert!(set_enabled("no-es-un-id", true).is_err());
    }
}
