//! Estado persistente de Mixer: canales, maestro, asignaciones y ajustes.
//!
//! - Toda entrada que llega de la interfaz se valida aquí (volúmenes 0..=1,
//!   ids de canal existentes, nombres ≤ 32 caracteres, máx. 12 canales,
//!   colores `#rrggbb`, íconos de una lista cerrada).
//! - [`ConfigStore`] guarda de forma atómica (`.tmp` + sync + rename) y
//!   conserva `config.json.bak` con la última copia buena.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::appkind::AppKind;
use crate::audio::devices::DeviceInfo;
use crate::voz::{BandView, MAX_PRESET_NAME, MAX_PRESETS, VozPreset};
use crate::{tr, trf};

pub const CONFIG_VERSION: u32 = 1;
/// Versión de Mixer (la de Cargo.toml, igual que tauri.conf.json y package.json).
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const MAX_CHANNELS: usize = 12;
pub const MAX_CHANNEL_NAME: usize = 32;
const MAX_EXE_NAME: usize = 260;
const MAX_ID_LEN: usize = 32;
const MAX_DEVICE_ID_LEN: usize = 128;
/// Dispositivos recordados de cada tipo (salidas y micrófonos).
pub const MAX_KNOWN_DEVICES: usize = 32;
const MAX_DEVICE_NAME: usize = 256;
const MAX_HARDWARE_PATH: usize = 256;
/// Dispositivos en un orden de prioridad (conectados, recordados y apagados).
const MAX_DEVICE_ORDER: usize = 64;
/// Códigos viejos de dispositivos que Mixer reconoció con uno nuevo.
const MAX_REPLACED: usize = 64;
/// Apps que el usuario dejó en "Sin asignar" a propósito (no se asignan solas).
const MAX_MANUAL_UNASSIGNED: usize = 500;

/// Íconos que puede tener un canal (la interfaz dibuja cada uno).
pub const ICONS: [&str; 12] = [
    "gamepad",
    "chat",
    "play",
    "music",
    "browser",
    "video",
    "mic",
    "headphones",
    "speaker",
    "star",
    "bolt",
    "globe",
];

// ---------------------------------------------------------------------------
// Modelo
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub version: u32,
    /// Maestro de las 0.1.x (volumen propio que multiplicaba cada canal). Desde
    /// la 0.2.0 el Maestro es el volumen de Windows de la salida
    /// predeterminada: se lee una vez para pasarlo a los canales
    /// ([`Config::fold_legacy_master`]) y ya no se guarda.
    #[serde(default, rename = "master", skip_serializing)]
    pub legacy_master: Option<LegacyMaster>,
    pub channels: Vec<Channel>,
    /// exe en minúsculas -> id de canal.
    pub assignments: BTreeMap<String, String>,
    /// Apps liberadas mientras estaban cerradas: Windows recuerda su salida y
    /// su volumen por ejecutable, así que se devuelven al predeterminado y al
    /// 100 % la próxima vez que suenen.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub pending_release: BTreeSet<String>,
    #[serde(default)]
    pub settings: Settings,
    /// Tamaño y posición de la ventana (se guardan aquí y no con el plugin
    /// window-state, que escribiría fuera de %APPDATA%\Mixer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<WindowState>,
    /// Última versión de Mixer que se abrió con esta config. Si es otra (o
    /// falta: config de la 0.1.x), se muestran las novedades de la actual.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_version: Option<String>,
    /// Canal que mueven las teclas de volumen (el dial). `None` = Windows
    /// las maneja como siempre (mueven el Maestro).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dial_channel: Option<String>,
    /// Atajo de teclado del micrófono, o ninguno.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mic_hotkey: Option<MicHotkey>,
    /// Preajustes propios del ecualizador de "Mejorar voz".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub voz_presets: Vec<VozPreset>,
    /// Los del ecualizador de "Mejorar sonido" (otra lista: una curva para
    /// la voz no sirve para unos auriculares).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sound_presets: Vec<VozPreset>,
    /// Salidas que Mixer ya vio: si se desconectan se siguen mostrando
    /// (en amarillo) hasta que vuelvan o se olviden.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub known_outputs: Vec<DeviceInfo>,
    /// Lo mismo con los micrófonos.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub known_inputs: Vec<DeviceInfo>,
    /// Prioridad de micrófonos: el primero conectado es el predeterminado de
    /// Windows. Vacía hasta que el usuario elige u ordena en Mixer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub input_order: Vec<String>,
    /// Código viejo -> nuevo de los aparatos a los que Windows les cambió el
    /// suyo (para pasar también sus mejoras).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub replaced_devices: BTreeMap<String, String>,
    /// Problemas de los efectos cuyo aviso se descartó (ver `effects.rs`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects_dismissed: Vec<String>,
    /// Apps que el usuario devolvió a "Sin asignar": no se asignan solas.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub manual_unassigned: BTreeSet<String>,
    /// Ya se pusieron los tipos de app por defecto a los canales de ejemplo
    /// (una config de antes de la 0.6 no los tiene).
    #[serde(default)]
    pub auto_kinds_seeded: bool,
}

/// Qué hace el atajo del micrófono.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MicHotkeyMode {
    /// Silenciado; se abre mientras se mantiene la tecla.
    PushToTalk,
    /// Cada pulsación silencia o activa.
    Toggle,
    /// Abierto; se silencia mientras se mantiene la tecla.
    PushToMute,
}

/// Atajo del micrófono: una tecla (código de tecla virtual de Windows) con
/// Ctrl, Alt o Shift opcionales.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MicHotkey {
    pub key: u32,
    #[serde(default)]
    pub ctrl: bool,
    #[serde(default)]
    pub alt: bool,
    #[serde(default)]
    pub shift: bool,
    pub mode: MicHotkeyMode,
    /// Sonido corto al silenciar y al activar.
    #[serde(default)]
    pub sound: bool,
    /// Posición del aviso en la 0.3.0 (ahora es general, en
    /// `settings.osd`): se lee una vez para pasarla y ya no se guarda.
    #[serde(default, rename = "osd", skip_serializing)]
    pub legacy_osd: Option<OsdPosition>,
}

/// Posición de los avisos en pantalla. `Off` solo existe para leer configs
/// de la 0.3.0 (se pasa a `OsdSettings::mic = false`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OsdPosition {
    /// "No" de la 0.3.0. Al cargar se convierte (`fold_legacy_osd`); si
    /// aun así llega a los avisos, se trata como `BottomRight`.
    Off,
    /// Junto a la bandeja, donde sale el mezclador pequeño.
    #[default]
    BottomRight,
    TopCenter,
    BottomCenter,
}

impl MicHotkey {
    /// Teclas que no sirven como atajo: botones del mouse, modificadores
    /// solos, Windows, las de volumen (las usa el dial) y las reservadas.
    pub fn check(&self) -> Result<(), ConfigError> {
        let forbidden = matches!(
            self.key,
            0x00..=0x07 | 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5 | 0xAD..=0xAF | 0xE5 | 0xFF..
        );
        if forbidden {
            Err(ConfigError::InvalidHotkey)
        } else {
            Ok(())
        }
    }
}

/// Maestro guardado por las 0.1.x.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LegacyMaster {
    pub volume: f32,
    pub muted: bool,
}

/// Geometría de la ventana en píxeles físicos: posición exterior y tamaño interior.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowState {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

impl WindowState {
    /// Valores razonables (lo demás se ignora y la ventana sale centrada).
    pub fn is_plausible(&self) -> bool {
        let coord = -32_000..=32_000;
        let side = 200..=16_384;
        coord.contains(&self.x)
            && coord.contains(&self.y)
            && side.contains(&self.width)
            && side.contains(&self.height)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub color: String,
    /// `None` = predeterminado de Windows. Si no, el primero de
    /// `device_order`: el que el usuario prefiere.
    pub device_id: Option<String>,
    /// Prioridad de salidas: suena la primera que esté conectada. Se guarda
    /// aunque el canal siga al predeterminado de Windows.
    #[serde(default)]
    pub device_order: Vec<String>,
    pub volume: f32,
    pub muted: bool,
    /// Tipos de app que este canal recibe solo cuando suenan por primera
    /// vez. Cada tipo está como mucho en un canal.
    #[serde(default)]
    pub auto_kinds: Vec<AppKind>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub start_with_windows: bool,
    pub start_minimized: bool,
    pub theme: Theme,
    /// Avisos en pantalla (atajo del micrófono y volumen del dial).
    pub osd: OsdSettings,
    /// Idioma: automático (el de Windows), español o inglés.
    pub language: crate::i18n::Language,
    /// Icono siempre visible junto al reloj (ver `tray_pin`). `None`: Mixer
    /// aún no lo ha activado por primera vez.
    pub tray_visible: Option<bool>,
    /// Buscar una versión nueva al abrir Mixer (solo avisa; no descarga).
    pub check_updates: bool,
}

/// Avisos en pantalla: dónde salen y cuáles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OsdSettings {
    pub position: OsdPosition,
    /// Al silenciar o activar el micrófono con su atajo.
    pub mic: bool,
    /// Al mover con el dial el canal marcado.
    pub volume: bool,
    /// Al conectar o desconectar un dispositivo.
    pub devices: bool,
}

impl OsdSettings {
    /// `Off` no es una posición válida aquí (solo de la 0.3.0): equivale a
    /// apagar los avisos, que salen abajo a la derecha si se vuelven a activar.
    pub fn normalized(self) -> Self {
        if self.position != OsdPosition::Off {
            return self;
        }
        Self {
            position: OsdPosition::BottomRight,
            mic: false,
            volume: false,
            devices: false,
        }
    }
}

impl Default for OsdSettings {
    fn default() -> Self {
        Self {
            position: OsdPosition::BottomRight,
            mic: true,
            volume: true,
            devices: true,
        }
    }
}

/// Cambio parcial de ajustes desde la ventana: solo lo que el usuario tocó.
/// Se combina con los ajustes vigentes (así no pisa un cambio hecho a la vez
/// desde la bandeja). Campos desconocidos = error.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsPatch {
    pub start_with_windows: Option<bool>,
    pub start_minimized: Option<bool>,
    pub theme: Option<Theme>,
    pub osd: Option<OsdSettings>,
    pub language: Option<crate::i18n::Language>,
    pub tray_visible: Option<bool>,
    pub check_updates: Option<bool>,
}

impl SettingsPatch {
    pub fn apply(self, current: &Settings) -> Settings {
        Settings {
            start_with_windows: self
                .start_with_windows
                .unwrap_or(current.start_with_windows),
            start_minimized: self.start_minimized.unwrap_or(current.start_minimized),
            theme: self.theme.unwrap_or(current.theme),
            osd: self.osd.map_or(current.osd, OsdSettings::normalized),
            language: self.language.unwrap_or(current.language),
            tray_visible: self.tray_visible.or(current.tray_visible),
            check_updates: self.check_updates.unwrap_or(current.check_updates),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            start_with_windows: true,
            start_minimized: true,
            theme: Theme::Dark,
            osd: OsdSettings::default(),
            language: crate::i18n::Language::Auto,
            tray_visible: None,
            check_updates: true,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        let channel = |id: &str, name: &str, icon: &str, color: &str, volume: f32| Channel {
            id: id.into(),
            name: name.into(),
            icon: icon.into(),
            color: color.into(),
            device_id: None,
            device_order: Vec::new(),
            volume,
            muted: false,
            auto_kinds: default_kinds(id),
        };
        Self {
            version: CONFIG_VERSION,
            legacy_master: None,
            channels: vec![
                channel("game", tr!("En juego", "Game"), "gamepad", "#2dd4a8", 0.5),
                channel("chat", tr!("Chat", "Chat"), "chat", "#3aa8f5", 0.7),
                channel("media", tr!("Medios", "Media"), "play", "#f0478f", 1.0),
            ],
            assignments: BTreeMap::new(),
            pending_release: BTreeSet::new(),
            // Instalación nueva: no hay novedades que mostrar.
            last_version: Some(CURRENT_VERSION.to_owned()),
            dial_channel: None,
            mic_hotkey: None,
            settings: Settings::default(),
            window: None,
            voz_presets: Vec::new(),
            sound_presets: Vec::new(),
            known_outputs: Vec::new(),
            known_inputs: Vec::new(),
            input_order: Vec::new(),
            replaced_devices: BTreeMap::new(),
            effects_dismissed: Vec::new(),
            manual_unassigned: BTreeSet::new(),
            auto_kinds_seeded: true,
        }
    }
}

/// Tipos que reciben los canales de ejemplo (por su id).
fn default_kinds(channel_id: &str) -> Vec<AppKind> {
    match channel_id {
        "game" => vec![AppKind::Game],
        "chat" => vec![AppKind::Chat],
        "media" => vec![AppKind::Browser, AppKind::Media],
        _ => Vec::new(),
    }
}

/// Cambios parciales de un canal (lo que manda el editor de canal).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelPatch {
    pub name: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    /// Tipos de app que recibe solo; se quitan de los otros canales.
    pub auto_kinds: Option<Vec<AppKind>>,
}

/// Volumen que recibe cada app del canal: el del canal, o 0 si está en
/// silencio. (El Maestro es el volumen de Windows de la salida
/// predeterminada: Windows lo aplica encima, no se multiplica aquí).
pub fn effective_volume(channel: &Channel) -> f32 {
    if channel.muted { 0.0 } else { channel.volume }
}

// ---------------------------------------------------------------------------
// Errores y validación
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    InvalidVolume,
    UnknownChannel(String),
    InvalidName,
    InvalidColor,
    InvalidIcon,
    TooManyChannels,
    InvalidExe,
    UnknownApp(String),
    UnknownDevice(String),
    InvalidOrder,
    InvalidHotkey,
    InvalidPresetName,
    InvalidBands,
    TooManyPresets,
    /// El archivo cargado no cumple las reglas (solo al leer de disco).
    InvalidFile(String),
    /// Windows no dejó hacer el cambio (el texto se muestra tal cual).
    Audio(&'static str),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // En el idioma en uso: estos mensajes llegan a la ventana.
        let text = match self {
            Self::InvalidVolume => {
                trf!(
                    "El volumen debe estar entre 0 y 1.",
                    "The volume must be between 0 and 1."
                )
            }
            Self::UnknownChannel(id) => {
                let id = short(id);
                trf!("No existe el canal {id:?}.", "There's no channel {id:?}.")
            }
            Self::InvalidName => trf!(
                "El nombre del canal debe tener entre 1 y {MAX_CHANNEL_NAME} caracteres.",
                "The channel name must have between 1 and {MAX_CHANNEL_NAME} characters."
            ),
            Self::InvalidColor => trf!(
                "El color debe tener el formato #rrggbb.",
                "The color must use the #rrggbb format."
            ),
            Self::InvalidIcon => trf!("Ícono no válido.", "Invalid icon."),
            Self::TooManyChannels => trf!(
                "Como máximo puede haber {MAX_CHANNELS} canales.",
                "There can be at most {MAX_CHANNELS} channels."
            ),
            Self::InvalidExe => trf!(
                "Nombre de ejecutable no válido.",
                "Invalid executable name."
            ),
            Self::UnknownApp(exe) => {
                let exe = short(exe);
                trf!(
                    "No hay ninguna app {exe:?} sonando ni asignada.",
                    "No app {exe:?} is playing or assigned."
                )
            }
            Self::UnknownDevice(id) => {
                let id = short(id);
                trf!(
                    "El dispositivo {id:?} no está conectado.",
                    "The device {id:?} isn't connected."
                )
            }
            Self::InvalidHotkey => trf!(
                "Esa tecla no sirve como atajo.",
                "That key can't be used as a shortcut."
            ),
            Self::InvalidPresetName => trf!(
                "El nombre del preajuste debe tener entre 1 y {MAX_PRESET_NAME} caracteres.",
                "The preset name must have between 1 and {MAX_PRESET_NAME} characters."
            ),
            Self::InvalidBands => trf!(
                "El ecualizador debe tener 8 bandas.",
                "The equalizer must have 8 bands."
            ),
            Self::TooManyPresets => trf!(
                "Como máximo puede haber {MAX_PRESETS} preajustes.",
                "There can be at most {MAX_PRESETS} presets."
            ),
            Self::InvalidOrder => trf!(
                "El nuevo orden no contiene exactamente los canales actuales.",
                "The new order doesn't contain exactly the current channels."
            ),
            Self::InvalidFile(why) => {
                trf!(
                    "Configuración no válida: {why}",
                    "Invalid configuration: {why}"
                )
            }
            Self::Audio(why) => (*why).to_string(),
        };
        f.write_str(&text)
    }
}

impl std::error::Error for ConfigError {}

/// Recorta textos que vienen de fuera antes de devolverlos en un error.
fn short(text: &str) -> String {
    const MAX: usize = 64;
    if text.chars().count() <= MAX {
        text.to_owned()
    } else {
        text.chars().take(MAX).chain(std::iter::once('…')).collect()
    }
}

pub fn check_volume(volume: f32) -> Result<f32, ConfigError> {
    if volume.is_finite() && (0.0..=1.0).contains(&volume) {
        Ok(volume)
    } else {
        Err(ConfigError::InvalidVolume)
    }
}

pub fn check_name(name: &str) -> Result<String, ConfigError> {
    let name = name.trim();
    let len = name.chars().count();
    if len == 0 || len > MAX_CHANNEL_NAME || name.chars().any(char::is_control) {
        return Err(ConfigError::InvalidName);
    }
    Ok(name.to_owned())
}

/// Nombre de un preajuste de voz, sin espacios a los lados.
pub fn check_preset_name(name: &str) -> Result<String, ConfigError> {
    let name = name.trim();
    let len = name.chars().count();
    if len == 0 || len > MAX_PRESET_NAME || name.chars().any(char::is_control) {
        return Err(ConfigError::InvalidPresetName);
    }
    Ok(name.to_owned())
}

/// Acepta `#rrggbb` y lo devuelve en minúsculas.
pub fn check_color(color: &str) -> Result<String, ConfigError> {
    let hex = color.strip_prefix('#').ok_or(ConfigError::InvalidColor)?;
    if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(color.to_ascii_lowercase())
    } else {
        Err(ConfigError::InvalidColor)
    }
}

pub fn check_icon(icon: &str) -> Result<String, ConfigError> {
    if ICONS.contains(&icon) {
        Ok(icon.to_owned())
    } else {
        Err(ConfigError::InvalidIcon)
    }
}

/// Nombre de ejecutable normalizado (minúsculas, sin rutas ni caracteres raros).
pub fn normalize_exe(exe: &str) -> Result<String, ConfigError> {
    let exe = exe.trim().to_lowercase();
    let len = exe.chars().count();
    let bad = |c: char| {
        c.is_control() || matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
    };
    if len == 0 || len > MAX_EXE_NAME || exe.chars().any(bad) || exe == "." || exe == ".." {
        return Err(ConfigError::InvalidExe);
    }
    Ok(exe)
}

fn check_channel_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Formato de id de endpoint de Windows: `{0.0.0.00000000}.{guid}`.
/// Guarda un preajuste propio en `list`; con el nombre de uno que ya existe
/// (sin mirar mayúsculas), lo reemplaza.
fn save_preset(
    list: &mut Vec<VozPreset>,
    name: &str,
    bands: &[BandView],
) -> Result<(), ConfigError> {
    let name = check_preset_name(name)?;
    let bands = crate::voz::clean_bands(bands).ok_or(ConfigError::InvalidBands)?;
    let key = name.to_lowercase();
    if let Some(p) = list.iter_mut().find(|p| p.name.to_lowercase() == key) {
        p.name = name;
        p.bands = bands;
        return Ok(());
    }
    if list.len() >= MAX_PRESETS {
        return Err(ConfigError::TooManyPresets);
    }
    list.push(VozPreset { name, bands });
    Ok(())
}

/// Nombre de dispositivo que se puede guardar: no vacío, acotado y sin
/// caracteres de control.
fn is_valid_device_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= MAX_DEVICE_NAME
        && !name.chars().any(char::is_control)
}

fn is_valid_hardware(path: &str) -> bool {
    !path.is_empty()
        && path.chars().count() <= MAX_HARDWARE_PATH
        && !path.chars().any(char::is_control)
}

/// Un orden de dispositivos que llega de fuera: ids con buena forma, sin
/// repetir y acotado.
fn check_device_order(order: &[String]) -> Result<Vec<String>, ConfigError> {
    let mut clean: Vec<String> = Vec::with_capacity(order.len().min(MAX_DEVICE_ORDER));
    for id in order {
        if !is_plausible_device_id(id) {
            return Err(ConfigError::UnknownDevice(id.clone()));
        }
        if clean.len() < MAX_DEVICE_ORDER && !clean.iter().any(|c| c.eq_ignore_ascii_case(id)) {
            clean.push(id.clone());
        }
    }
    Ok(clean)
}

/// `new` ocupa el sitio de `old`; si ya estaba, queda en el mejor de los dos.
fn replace_in_order(order: &mut Vec<String>, old: &str, new: &str) {
    let Some(at) = order.iter().position(|o| o.eq_ignore_ascii_case(old)) else {
        return;
    };
    order[at] = new.to_owned();
    let mut seen = false;
    order.retain(|o| {
        let same = o.eq_ignore_ascii_case(new);
        let keep = !same || !seen;
        seen |= same;
        keep
    });
}

/// Nombre sin el "2- " que Windows añade a un segundo registro del mismo
/// modelo: "Micrófono (2- USB Audio)" -> "micrófono (usb audio)".
fn plain_name(name: &str) -> String {
    let lower = name.to_lowercase();
    let Some((before, rest)) = lower.split_once('(') else {
        return lower;
    };
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    match rest[digits..].strip_prefix("- ") {
        Some(plain) if digits > 0 => format!("{before}({plain}"),
        _ => lower,
    }
}

/// Modelo del aparato: su ruta sin la última parte, que es la del puerto o
/// el número de serie.
fn hardware_model(path: &str) -> &str {
    path.rsplit_once('\\').map_or(path, |(model, _)| model)
}

/// Recordados que ya no existen pero son el mismo aparato que uno conectado
/// (pares viejo, nuevo). Mismo nombre y tipo, y además:
/// - la misma ruta física (Windows volvió a crear el dispositivo), o
/// - el mismo modelo, si el conectado acaba de aparecer (otro puerto), o
/// - recordado de antes de la 0.9, sin ruta física.
///
/// Con dos conectados que podrían ser él no se decide nada.
fn moved_devices(
    known: &[DeviceInfo],
    active: &[DeviceInfo],
    present: &[&DeviceInfo],
) -> Vec<(String, String)> {
    let same_id = |a: &DeviceInfo, b: &DeviceInfo| a.id.eq_ignore_ascii_case(&b.id);
    let mut pairs = Vec::new();
    for old in known {
        if present.iter().any(|p| same_id(p, old)) {
            continue;
        }
        let alike: Vec<&DeviceInfo> = active
            .iter()
            .filter(|new| new.kind == old.kind && plain_name(&new.name) == plain_name(&old.name))
            .filter(|new| is_plausible_device_id(&new.id))
            .collect();
        let exact: Vec<&&DeviceInfo> = alike
            .iter()
            .filter(|new| old.hardware.is_some() && new.hardware == old.hardware)
            .collect();
        let found = if let [only] = exact.as_slice() {
            Some(**only)
        } else if let [only] = alike.as_slice() {
            let fresh = !known.iter().any(|k| same_id(k, only));
            let fits = match (&old.hardware, &only.hardware) {
                (None, _) => true,
                (Some(a), Some(b)) => fresh && hardware_model(a) == hardware_model(b),
                (Some(_), None) => false,
            };
            fits.then_some(*only)
        } else {
            None
        };
        if let Some(new) = found {
            pairs.push((old.id.clone(), new.id.clone()));
        }
    }
    pairs
}

/// Pone al día la lista recordada con los dispositivos activos (nombre y
/// tipo actuales). Si pasa del máximo, se olvidan primero los desconectados
/// más antiguos. Devuelve si cambió algo.
fn remember(known: &mut Vec<DeviceInfo>, active: &[DeviceInfo]) -> bool {
    let mut changed = false;
    for device in active {
        if !is_plausible_device_id(&device.id) || !is_valid_device_name(&device.name) {
            continue;
        }
        let mut device = device.clone();
        device.hardware = device.hardware.filter(|h| is_valid_hardware(h));
        match known
            .iter_mut()
            .find(|k| k.id.eq_ignore_ascii_case(&device.id))
        {
            Some(k) if *k == device => {}
            Some(k) => {
                *k = device;
                changed = true;
            }
            None => {
                known.push(device);
                changed = true;
            }
        }
    }
    while known.len() > MAX_KNOWN_DEVICES {
        let gone = known
            .iter()
            .position(|k| !active.iter().any(|d| d.id.eq_ignore_ascii_case(&k.id)));
        match gone {
            Some(i) => known.remove(i),
            None => break,
        };
        changed = true;
    }
    if known.len() > MAX_KNOWN_DEVICES {
        known.truncate(MAX_KNOWN_DEVICES);
        changed = true;
    }
    changed
}

pub fn is_plausible_device_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_DEVICE_ID_LEN
        && id
            .chars()
            .all(|c| c.is_ascii_hexdigit() || matches!(c, '{' | '}' | '.' | '-'))
}

// ---------------------------------------------------------------------------
// Operaciones (todas validan antes de tocar nada)
// ---------------------------------------------------------------------------

impl Config {
    pub fn channel(&self, id: &str) -> Option<&Channel> {
        self.channels.iter().find(|c| c.id == id)
    }

    fn channel_mut(&mut self, id: &str) -> Result<&mut Channel, ConfigError> {
        self.channels
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| ConfigError::UnknownChannel(id.to_owned()))
    }

    /// Volumen efectivo de las apps del canal `id`.
    pub fn effective_volume(&self, id: &str) -> Option<f32> {
        self.channel(id).map(effective_volume)
    }

    /// Apps asignadas al canal `id`.
    pub fn apps_in(&self, id: &str) -> Vec<String> {
        self.assignments
            .iter()
            .filter(|(_, ch)| ch.as_str() == id)
            .map(|(exe, _)| exe.clone())
            .collect()
    }

    /// Cambia el atajo del micrófono (`None` = ninguno).
    pub fn set_mic_hotkey(&mut self, hotkey: Option<MicHotkey>) -> Result<(), ConfigError> {
        if let Some(hotkey) = &hotkey {
            hotkey.check()?;
        }
        self.mic_hotkey = hotkey;
        Ok(())
    }

    /// El usuario descartó el aviso de los problemas `signatures`. Se suman
    /// a los de antes (pueden ser de un dispositivo que ahora no está
    /// conectado); al arreglar se olvidan todos.
    pub fn dismiss_effects(&mut self, signatures: Vec<String>) {
        for s in signatures {
            self.effects_dismissed.retain(|d| *d != s);
            self.effects_dismissed.push(s);
        }
        let extra = self.effects_dismissed.len().saturating_sub(MAX_REPLACED);
        self.effects_dismissed.drain(..extra);
    }

    /// Pasa la posición del aviso de la 0.3.0 (dentro del atajo) a la opción
    /// general. Devuelve `true` si había algo que pasar (hay que guardar).
    /// Con "No" (`Off`) se apagan los dos avisos: quien no quería avisos no
    /// debe encontrarse el nuevo del volumen. También corrige un `Off` puesto
    /// a mano en la opción general.
    pub fn fold_legacy_osd(&mut self) -> bool {
        let mut changed = false;
        if let Some(legacy) = self.mic_hotkey.as_mut().and_then(|h| h.legacy_osd.take()) {
            self.settings.osd.position = legacy;
            changed = true;
        }
        let normalized = self.settings.osd.normalized();
        changed |= normalized != self.settings.osd;
        self.settings.osd = normalized;
        changed
    }

    /// Olvida un atajo del micrófono no válido (config editada a mano).
    /// Devuelve `true` si cambió algo.
    pub fn drop_invalid_mic_hotkey(&mut self) -> bool {
        let invalid = self.mic_hotkey.is_some_and(|h| h.check().is_err());
        if invalid {
            self.mic_hotkey = None;
        }
        invalid
    }

    /// Olvida un canal del dial que ya no existe (config editada a mano).
    /// Devuelve `true` si cambió algo.
    pub fn drop_stale_dial_channel(&mut self) -> bool {
        let stale = self
            .dial_channel
            .as_deref()
            .is_some_and(|id| self.channel(id).is_none());
        if stale {
            self.dial_channel = None;
        }
        stale
    }

    /// Pasa el Maestro de las 0.1.x a los canales para que nada suene distinto
    /// tras actualizar: cada canal queda con maestro × canal y, si el Maestro
    /// estaba en silencio, en silencio. Devuelve `true` si había algo que pasar
    /// (hay que guardar). Un valor no válido se descarta.
    pub fn fold_legacy_master(&mut self) -> bool {
        let Some(master) = self.legacy_master.take() else {
            return false;
        };
        if check_volume(master.volume).is_ok() {
            for channel in &mut self.channels {
                channel.volume = (channel.volume * master.volume).clamp(0.0, 1.0);
                channel.muted |= master.muted;
            }
        }
        true
    }

    pub fn set_channel_volume(&mut self, id: &str, volume: f32) -> Result<(), ConfigError> {
        let volume = check_volume(volume)?;
        self.channel_mut(id)?.volume = volume;
        Ok(())
    }

    pub fn set_channel_mute(&mut self, id: &str, muted: bool) -> Result<(), ConfigError> {
        self.channel_mut(id)?.muted = muted;
        Ok(())
    }

    /// Fija la salida del canal. Que el dispositivo exista lo comprueba el
    /// motor (conoce la lista actual); aquí solo se valida el formato.
    pub fn set_channel_device(
        &mut self,
        id: &str,
        device_id: Option<String>,
    ) -> Result<(), ConfigError> {
        if let Some(d) = &device_id
            && !is_plausible_device_id(d)
        {
            return Err(ConfigError::UnknownDevice(d.clone()));
        }
        let channel = self.channel_mut(id)?;
        if let Some(d) = &device_id {
            channel.device_order.retain(|o| !o.eq_ignore_ascii_case(d));
            channel.device_order.insert(0, d.clone());
            channel.device_order.truncate(MAX_DEVICE_ORDER);
        }
        channel.device_id = device_id;
        Ok(())
    }

    /// Prioridad de salidas del canal: la primera pasa a ser la elegida.
    pub fn set_channel_order(&mut self, id: &str, order: &[String]) -> Result<(), ConfigError> {
        let order = check_device_order(order)?;
        let channel = self.channel_mut(id)?;
        channel.device_id = order.first().cloned();
        channel.device_order = order;
        Ok(())
    }

    /// Prioridad de micrófonos.
    pub fn set_input_order(&mut self, order: &[String]) -> Result<(), ConfigError> {
        self.input_order = check_device_order(order)?;
        Ok(())
    }

    /// Los aparatos conectados que Windows presenta con un código nuevo
    /// (tras actualizarse, o en otro puerto USB) toman el sitio del viejo:
    /// en los canales, en el orden y en lo recordado. Solo si no hay duda.
    /// `present` son los conectados y deshabilitados; hay que llamarla antes
    /// de [`Config::remember_outputs`] o `remember_inputs`. Devuelve los
    /// pares (viejo, nuevo).
    pub fn adopt_outputs(
        &mut self,
        active: &[DeviceInfo],
        present: &[&DeviceInfo],
    ) -> Vec<(String, String)> {
        let pairs = moved_devices(&self.known_outputs, active, present);
        for (old, new) in &pairs {
            for channel in &mut self.channels {
                if channel
                    .device_id
                    .as_ref()
                    .is_some_and(|d| d.eq_ignore_ascii_case(old))
                {
                    channel.device_id = Some(new.clone());
                }
                replace_in_order(&mut channel.device_order, old, new);
                // El elegido es siempre el primero.
                if let Some(d) = &channel.device_id
                    && channel.device_order.first() != Some(d)
                {
                    let d = d.clone();
                    channel.device_order.retain(|o| !o.eq_ignore_ascii_case(&d));
                    channel.device_order.insert(0, d);
                }
            }
            self.known_outputs
                .retain(|k| !k.id.eq_ignore_ascii_case(old));
            self.note_replaced(old, new);
        }
        pairs
    }

    /// Lo mismo con los micrófonos.
    pub fn adopt_inputs(
        &mut self,
        active: &[DeviceInfo],
        present: &[&DeviceInfo],
    ) -> Vec<(String, String)> {
        let pairs = moved_devices(&self.known_inputs, active, present);
        for (old, new) in &pairs {
            replace_in_order(&mut self.input_order, old, new);
            self.known_inputs
                .retain(|k| !k.id.eq_ignore_ascii_case(old));
            self.note_replaced(old, new);
        }
        pairs
    }

    fn note_replaced(&mut self, old: &str, new: &str) {
        let (old, new) = (old.to_ascii_lowercase(), new.to_ascii_lowercase());
        for target in self.replaced_devices.values_mut() {
            if *target == old {
                target.clone_from(&new);
            }
        }
        self.replaced_devices.remove(&new);
        self.replaced_devices.insert(old, new);
        while self.replaced_devices.len() > MAX_REPLACED {
            self.replaced_devices.pop_first();
        }
    }

    /// Asigna `exe` al canal o lo libera (`None`). Devuelve el canal anterior.
    pub fn assign(
        &mut self,
        exe: &str,
        channel: Option<&str>,
    ) -> Result<Option<String>, ConfigError> {
        let exe = normalize_exe(exe)?;
        match channel {
            Some(id) => {
                if self.channel(id).is_none() {
                    return Err(ConfigError::UnknownChannel(id.to_owned()));
                }
                self.pending_release.remove(&exe);
                Ok(self.assignments.insert(exe, id.to_owned()))
            }
            None => Ok(self.assignments.remove(&exe)),
        }
    }

    pub fn create_channel(
        &mut self,
        name: &str,
        icon: &str,
        color: &str,
    ) -> Result<Channel, ConfigError> {
        if self.channels.len() >= MAX_CHANNELS {
            return Err(ConfigError::TooManyChannels);
        }
        let channel = Channel {
            id: self.next_channel_id(),
            name: check_name(name)?,
            icon: check_icon(icon)?,
            color: check_color(color)?,
            device_id: None,
            device_order: Vec::new(),
            volume: 1.0,
            muted: false,
            auto_kinds: Vec::new(),
        };
        self.channels.push(channel.clone());
        Ok(channel)
    }

    fn next_channel_id(&self) -> String {
        (1..)
            .map(|n| format!("ch{n}"))
            .find(|id| self.channel(id).is_none())
            .unwrap_or_default()
    }

    pub fn update_channel(&mut self, id: &str, patch: ChannelPatch) -> Result<(), ConfigError> {
        // Validar todo antes de cambiar nada.
        let name = patch.name.as_deref().map(check_name).transpose()?;
        let icon = patch.icon.as_deref().map(check_icon).transpose()?;
        let color = patch.color.as_deref().map(check_color).transpose()?;
        if let Some(mut kinds) = patch.auto_kinds {
            self.channel(id)
                .ok_or_else(|| ConfigError::UnknownChannel(id.to_owned()))?;
            kinds.sort();
            kinds.dedup();
            for other in self.channels.iter_mut().filter(|c| c.id != id) {
                other.auto_kinds.retain(|k| !kinds.contains(k));
            }
            self.channel_mut(id)?.auto_kinds = kinds;
        }
        let channel = self.channel_mut(id)?;
        if let Some(name) = name {
            channel.name = name;
        }
        if let Some(icon) = icon {
            channel.icon = icon;
        }
        if let Some(color) = color {
            channel.color = color;
        }
        Ok(())
    }

    /// Borra el canal; devuelve las apps que quedaron sin asignar.
    pub fn delete_channel(&mut self, id: &str) -> Result<Vec<String>, ConfigError> {
        let index = self
            .channels
            .iter()
            .position(|c| c.id == id)
            .ok_or_else(|| ConfigError::UnknownChannel(id.to_owned()))?;
        self.channels.remove(index);
        let freed = self.apps_in(id);
        self.assignments.retain(|_, ch| ch != id);
        if self.dial_channel.as_deref() == Some(id) {
            self.dial_channel = None;
        }
        Ok(freed)
    }

    /// Marca el canal que mueve el dial (o ninguno). Debe existir.
    pub fn set_dial_channel(&mut self, id: Option<String>) -> Result<(), ConfigError> {
        if let Some(id) = &id
            && self.channel(id).is_none()
        {
            return Err(ConfigError::UnknownChannel(id.clone()));
        }
        self.dial_channel = id;
        Ok(())
    }

    /// Guarda un preajuste propio del ecualizador; con el nombre de uno que
    /// ya existe (sin mirar mayúsculas), lo reemplaza.
    pub fn save_voz_preset(&mut self, name: &str, bands: &[BandView]) -> Result<(), ConfigError> {
        save_preset(&mut self.voz_presets, name, bands)
    }

    /// Borra un preajuste propio (si no existe, no pasa nada).
    pub fn delete_voz_preset(&mut self, name: &str) {
        self.voz_presets.retain(|p| p.name != name);
    }

    /// Lo mismo para el ecualizador de "Mejorar sonido".
    pub fn save_sound_preset(&mut self, name: &str, bands: &[BandView]) -> Result<(), ConfigError> {
        save_preset(&mut self.sound_presets, name, bands)
    }

    pub fn delete_sound_preset(&mut self, name: &str) {
        self.sound_presets.retain(|p| p.name != name);
    }

    /// Una tecla de volumen sobre el canal del dial, como hace Windows con su
    /// volumen: pasos de 2 %, subir o bajar quita el silencio. Devuelve el id
    /// del canal si cambió algo.
    pub fn dial_step(&mut self, up: Option<bool>) -> Option<String> {
        const STEP: f32 = 0.02;
        let id = self.dial_channel.clone()?;
        let channel = self.channel_mut(&id).ok()?;
        match up {
            None => channel.muted = !channel.muted,
            Some(up) => {
                // Al siguiente punto de la rejilla de 2 % en esa dirección: un
                // 37 % sube a 38 % y baja a 36 %. El margen absorbe el error de
                // f32 (0.5 / 0.02 da 25.000002, no 25).
                let pos = channel.volume / STEP;
                let steps = if up {
                    (pos + 1e-3).floor() + 1.0
                } else {
                    (pos - 1e-3).ceil() - 1.0
                };
                channel.volume = (steps * STEP).clamp(0.0, 1.0);
                channel.muted = false;
            }
        }
        Some(id)
    }

    /// `ids` debe ser una permutación de los ids actuales.
    pub fn reorder_channels(&mut self, ids: &[String]) -> Result<(), ConfigError> {
        if ids.len() != self.channels.len() {
            return Err(ConfigError::InvalidOrder);
        }
        let mut reordered = Vec::with_capacity(ids.len());
        for id in ids {
            let index = self
                .channels
                .iter()
                .position(|c| &c.id == id)
                .ok_or(ConfigError::InvalidOrder)?;
            if reordered.iter().any(|c: &Channel| &c.id == id) {
                return Err(ConfigError::InvalidOrder);
            }
            reordered.push(self.channels[index].clone());
        }
        self.channels = reordered;
        Ok(())
    }

    /// Canal que recibe solo este tipo de app, si hay alguno.
    pub fn auto_channel(&self, kind: AppKind) -> Option<&str> {
        self.channels
            .iter()
            .find(|c| c.auto_kinds.contains(&kind))
            .map(|c| c.id.as_str())
    }

    /// La app se asignó (`true`) o se devolvió a "Sin asignar" a mano: en
    /// el segundo caso ya no se asigna sola.
    pub fn note_manual_assign(&mut self, exe: &str, assigned: bool) {
        if assigned {
            self.manual_unassigned.remove(exe);
        } else {
            self.manual_unassigned.insert(exe.to_owned());
            while self.manual_unassigned.len() > MAX_MANUAL_UNASSIGNED {
                self.manual_unassigned.pop_first();
            }
        }
    }

    /// Config de antes de la 0.6: los canales de ejemplo que sigan
    /// existiendo reciben sus tipos de app. Una sola vez.
    pub fn seed_auto_kinds(&mut self) -> bool {
        if self.auto_kinds_seeded {
            return false;
        }
        for channel in &mut self.channels {
            if channel.auto_kinds.is_empty() {
                channel.auto_kinds = default_kinds(&channel.id);
            }
        }
        self.auto_kinds_seeded = true;
        true
    }

    /// Recuerda las salidas conectadas ahora. Devuelve si cambió algo.
    pub fn remember_outputs(&mut self, active: &[DeviceInfo]) -> bool {
        remember(&mut self.known_outputs, active)
    }

    /// Recuerda los micrófonos conectados ahora. Devuelve si cambió algo.
    pub fn remember_inputs(&mut self, active: &[DeviceInfo]) -> bool {
        remember(&mut self.known_inputs, active)
    }

    /// Olvida un dispositivo recordado. Devuelve si estaba.
    pub fn forget_device(&mut self, id: &str) -> bool {
        let before = self.known_outputs.len() + self.known_inputs.len();
        self.known_outputs
            .retain(|d| !d.id.eq_ignore_ascii_case(id));
        self.known_inputs.retain(|d| !d.id.eq_ignore_ascii_case(id));
        let known = self.known_outputs.len() + self.known_inputs.len() != before;
        if known {
            self.input_order.retain(|o| !o.eq_ignore_ascii_case(id));
            for channel in &mut self.channels {
                channel.device_order.retain(|o| !o.eq_ignore_ascii_case(id));
                // Era el elegido: pasa al siguiente (o al de Windows).
                if channel
                    .device_id
                    .as_ref()
                    .is_some_and(|d| d.eq_ignore_ascii_case(id))
                {
                    channel.device_id = channel.device_order.first().cloned();
                }
            }
        }
        known
    }

    /// Comprueba un archivo leído de disco. Si algo no cuadra, se descarta
    /// entero (se usa la copia de seguridad o los valores por defecto).
    pub fn validate(&self) -> Result<(), ConfigError> {
        let invalid = |why: &str| ConfigError::InvalidFile(why.to_owned());
        if self.version != CONFIG_VERSION {
            return Err(invalid("versión desconocida"));
        }
        if self.channels.len() > MAX_CHANNELS {
            return Err(ConfigError::TooManyChannels);
        }
        for (i, c) in self.channels.iter().enumerate() {
            if !check_channel_id(&c.id) {
                return Err(invalid("id de canal no válido"));
            }
            if self.channels[..i].iter().any(|o| o.id == c.id) {
                return Err(invalid("id de canal repetido"));
            }
            check_name(&c.name)?;
            check_icon(&c.icon)?;
            check_color(&c.color)?;
            check_volume(c.volume)?;
            if let Some(d) = &c.device_id
                && !is_plausible_device_id(d)
            {
                return Err(invalid("id de dispositivo no válido"));
            }
            if check_device_order(&c.device_order).as_deref() != Ok(c.device_order.as_slice()) {
                return Err(invalid("orden de salidas no válido"));
            }
        }
        if check_device_order(&self.input_order).as_deref() != Ok(self.input_order.as_slice()) {
            return Err(invalid("orden de micrófonos no válido"));
        }
        if self.replaced_devices.len() > MAX_REPLACED
            || self
                .replaced_devices
                .iter()
                .any(|(a, b)| !is_plausible_device_id(a) || !is_plausible_device_id(b))
        {
            return Err(invalid("dispositivos reemplazados no válidos"));
        }
        if self.effects_dismissed.len() > MAX_REPLACED
            || self.effects_dismissed.iter().any(|s| s.len() > 256)
        {
            return Err(invalid("avisos descartados no válidos"));
        }
        for presets in [&self.voz_presets, &self.sound_presets] {
            if presets.len() > MAX_PRESETS {
                return Err(invalid("demasiados preajustes del ecualizador"));
            }
            for p in presets {
                if check_preset_name(&p.name)? != p.name
                    || crate::voz::clean_bands(&p.bands).as_ref() != Some(&p.bands)
                {
                    return Err(invalid("preajuste del ecualizador no válido"));
                }
            }
        }
        let mut kinds_seen = BTreeSet::new();
        for kind in self.channels.iter().flat_map(|c| &c.auto_kinds) {
            if !kinds_seen.insert(*kind) {
                return Err(invalid("tipo de app en dos canales"));
            }
        }
        if self.manual_unassigned.len() > MAX_MANUAL_UNASSIGNED {
            return Err(invalid("demasiadas apps sin asignar recordadas"));
        }
        for exe in &self.manual_unassigned {
            if normalize_exe(exe)? != *exe {
                return Err(invalid("app sin asignar con exe no normalizado"));
            }
        }
        for known in [&self.known_outputs, &self.known_inputs] {
            if known.len() > MAX_KNOWN_DEVICES {
                return Err(invalid("demasiados dispositivos recordados"));
            }
            for (i, d) in known.iter().enumerate() {
                if !is_plausible_device_id(&d.id)
                    || !is_valid_device_name(&d.name)
                    || d.hardware.as_deref().is_some_and(|h| !is_valid_hardware(h))
                {
                    return Err(invalid("dispositivo recordado no válido"));
                }
                if known[..i].iter().any(|o| o.id.eq_ignore_ascii_case(&d.id)) {
                    return Err(invalid("dispositivo recordado repetido"));
                }
            }
        }
        for exe in &self.pending_release {
            if normalize_exe(exe)? != *exe {
                return Err(invalid("pendiente con exe no normalizado"));
            }
        }
        for (exe, ch) in &self.assignments {
            if normalize_exe(exe)? != *exe {
                return Err(invalid("asignación con exe no normalizado"));
            }
            if self.channel(ch).is_none() {
                return Err(invalid("asignación a un canal que no existe"));
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Guardado y carga
// ---------------------------------------------------------------------------

/// Resultado de cargar la configuración: nunca falla; como mucho trae un aviso.
#[derive(Debug)]
pub struct Loaded {
    pub config: Config,
    pub warning: Option<String>,
}

/// Lee y escribe `config.json` en una carpeta (normalmente `%APPDATA%\Mixer`).
#[derive(Debug, Clone)]
pub struct ConfigStore {
    dir: PathBuf,
}

enum ReadError {
    Missing,
    Invalid,
}

impl ConfigStore {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// `%APPDATA%\Mixer`, o `None` si la variable no existe. La versión de
    /// desarrollo usa `%APPDATA%\Mixer-dev`: así nunca escribe la config de
    /// la versión instalada (que puede ser más vieja y no entenderla).
    pub fn default_dir() -> Option<PathBuf> {
        let name = if cfg!(debug_assertions) {
            "Mixer-dev"
        } else {
            "Mixer"
        };
        std::env::var_os("APPDATA").map(|appdata| PathBuf::from(appdata).join(name))
    }

    fn main_path(&self) -> PathBuf {
        self.dir.join("config.json")
    }

    fn bak_path(&self) -> PathBuf {
        self.dir.join("config.json.bak")
    }

    fn tmp_path(&self) -> PathBuf {
        self.dir.join("config.json.tmp")
    }

    /// Dónde se aparta un archivo que no se pudo leer.
    fn damaged_path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.dañado"))
    }

    /// Copia `name` (ilegible) a `<name>.dañado` antes de que un guardado lo
    /// pise, para poder recuperarlo a mano. Reemplaza una copia anterior.
    fn set_aside(&self, name: &str) -> bool {
        fs::copy(self.dir.join(name), self.damaged_path(name)).is_ok()
    }

    /// Aviso de que se usaron los valores por defecto, con lo que se apartó.
    fn defaults_warning(&self, problem: &str, names: &[&str]) -> String {
        let kept: Vec<String> = names
            .iter()
            .filter(|name| self.set_aside(name))
            .map(|name| format!("{name}.dañado"))
            .collect();
        if kept.is_empty() {
            trf!(
                "{problem}; se usaron los valores por defecto.",
                "{problem}; the default settings were used."
            )
        } else {
            let files = kept.join(tr!(" y ", " and "));
            let dir = self.dir.display();
            trf!(
                "{problem}; se usaron los valores por defecto. El archivo anterior se guardó como {files} en {dir}.",
                "{problem}; the default settings were used. The previous file was kept as {files} in {dir}."
            )
        }
    }

    /// Carga `config.json`; si falta o está dañado, prueba `config.json.bak`;
    /// si tampoco sirve, usa los valores por defecto. Nunca falla.
    pub fn load(&self) -> Loaded {
        let (config, warning) = match read_valid(&self.main_path()) {
            Ok(config) => (config, None),
            Err(ReadError::Missing) => match read_valid(&self.bak_path()) {
                Ok(config) => (
                    config,
                    Some(
                        tr!(
                            "No se encontró config.json; se recuperó la copia de seguridad.",
                            "config.json wasn't found; the backup copy was restored."
                        )
                        .into(),
                    ),
                ),
                // Primera vez: sin aviso.
                Err(ReadError::Missing) => (Config::default(), None),
                Err(ReadError::Invalid) => (
                    Config::default(),
                    Some(self.defaults_warning(
                        tr!(
                            "No había config.json y la copia de seguridad estaba dañada",
                            "There was no config.json and the backup copy was damaged"
                        ),
                        &["config.json.bak"],
                    )),
                ),
            },
            Err(ReadError::Invalid) => match read_valid(&self.bak_path()) {
                Ok(config) => {
                    self.set_aside("config.json");
                    (
                        config,
                        Some(
                            tr!(
                                "config.json estaba dañado; se recuperó la última copia buena.",
                                "config.json was damaged; the last good copy was restored."
                            )
                            .into(),
                        ),
                    )
                }
                Err(ReadError::Missing) => (
                    Config::default(),
                    Some(self.defaults_warning(
                        tr!(
                            "config.json estaba dañado y no había copia de seguridad",
                            "config.json was damaged and there was no backup copy"
                        ),
                        &["config.json"],
                    )),
                ),
                Err(ReadError::Invalid) => (
                    Config::default(),
                    Some(self.defaults_warning(
                        tr!(
                            "config.json y su copia de seguridad estaban dañados",
                            "config.json and its backup copy were damaged"
                        ),
                        &["config.json", "config.json.bak"],
                    )),
                ),
            },
        };
        Loaded { config, warning }
    }

    /// Guardado atómico: escribe `config.json.tmp`, lo sincroniza a disco,
    /// copia el `config.json` actual (si es válido) a `config.json.bak` y
    /// renombra el `.tmp` sobre `config.json`. Si se va la luz en cualquier
    /// punto queda o el archivo anterior entero o el nuevo entero.
    pub fn save(&self, config: &Config) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let data = serde_json::to_vec_pretty(config).map_err(io::Error::other)?;

        let tmp = self.tmp_path();
        {
            let mut file = File::create(&tmp)?;
            file.write_all(&data)?;
            file.sync_all()?;
        }

        let main = self.main_path();
        if read_valid(&main).is_ok() {
            let bak = self.bak_path();
            fs::copy(&main, &bak)?;
            OpenOptions::new().write(true).open(&bak)?.sync_all()?;
        }

        // En Windows, rename reemplaza el destino en una sola operación.
        fs::rename(&tmp, &main)
    }
}

fn read_valid(path: &Path) -> Result<Config, ReadError> {
    let data = match fs::read(path) {
        Ok(data) => data,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(ReadError::Missing),
        Err(_) => return Err(ReadError::Invalid),
    };
    let config: Config = serde_json::from_slice(&data).map_err(|_| ReadError::Invalid)?;
    config.validate().map_err(|_| ReadError::Invalid)?;
    Ok(config)
}

// ---------------------------------------------------------------------------
// Pruebas
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {

    #[test]
    fn tipos_de_app_por_canal() {
        let mut c = Config::default();
        assert_eq!(c.auto_channel(AppKind::Game), Some("game"));
        assert_eq!(c.auto_channel(AppKind::Browser), Some("media"));
        // Pasar los navegadores a Chat los quita de Medios.
        let patch = ChannelPatch {
            auto_kinds: Some(vec![AppKind::Chat, AppKind::Browser, AppKind::Chat]),
            ..ChannelPatch::default()
        };
        c.update_channel("chat", patch).unwrap();
        assert_eq!(c.auto_channel(AppKind::Browser), Some("chat"));
        assert_eq!(
            c.channel("chat").unwrap().auto_kinds,
            [AppKind::Chat, AppKind::Browser]
        );
        assert_eq!(c.channel("media").unwrap().auto_kinds, [AppKind::Media]);
        assert!(c.validate().is_ok());
        // Un tipo en dos canales es un archivo no válido.
        c.channels[0].auto_kinds.push(AppKind::Media);
        assert!(c.validate().is_err());
    }

    #[test]
    fn config_vieja_recibe_tipos_una_vez() {
        let mut c = Config::default();
        for ch in &mut c.channels {
            ch.auto_kinds.clear();
        }
        c.auto_kinds_seeded = false;
        assert!(c.seed_auto_kinds());
        assert_eq!(c.auto_channel(AppKind::Chat), Some("chat"));
        c.channels[1].auto_kinds.clear();
        assert!(!c.seed_auto_kinds(), "solo una vez");
        assert_eq!(c.auto_channel(AppKind::Chat), None);
    }

    #[test]
    fn recuerda_apps_dejadas_sin_asignar() {
        let mut c = Config::default();
        c.note_manual_assign("chrome.exe", false);
        assert!(c.manual_unassigned.contains("chrome.exe"));
        c.note_manual_assign("chrome.exe", true);
        assert!(!c.manual_unassigned.contains("chrome.exe"));
    }

    fn device(id: &str, name: &str) -> DeviceInfo {
        DeviceInfo {
            id: id.to_owned(),
            name: name.to_owned(),
            kind: crate::audio::devices::DeviceKind::Headphones,
            hardware: None,
        }
    }

    fn usb(id: &str, name: &str, port: &str) -> DeviceInfo {
        DeviceInfo {
            hardware: Some(format!("USB\\VID_0B05&PID_1B84&MI_00\\{port}")),
            ..device(id, name)
        }
    }

    const OLD: &str = "{0.0.0.00000000}.{a1}";
    const NEW: &str = "{0.0.0.00000000}.{b2}";
    const OTHER: &str = "{0.0.0.00000000}.{c3}";

    #[test]
    fn reconoce_el_aparato_con_codigo_nuevo() {
        let mut c = Config::default();
        c.remember_outputs(&[
            usb(OLD, "Auriculares (ROG)", "9&1"),
            device(OTHER, "Monitor"),
        ]);
        c.set_channel_order("chat", &[OLD.into(), OTHER.into()])
            .unwrap();
        c.set_channel_order("media", &[OTHER.into(), OLD.into()])
            .unwrap();
        // Windows se actualizó: misma ruta física, otro código.
        let now = [
            usb(NEW, "Auriculares (ROG)", "9&1"),
            device(OTHER, "Monitor"),
        ];
        let present: Vec<&DeviceInfo> = now.iter().collect();
        assert_eq!(c.adopt_outputs(&now, &present), [(OLD.into(), NEW.into())]);
        assert_eq!(c.channel("chat").unwrap().device_id.as_deref(), Some(NEW));
        assert_eq!(c.channel("chat").unwrap().device_order, [NEW, OTHER]);
        assert_eq!(c.channel("media").unwrap().device_order, [OTHER, NEW]);
        c.remember_outputs(&now);
        assert_eq!(c.known_outputs.len(), 2, "el viejo ya no sale desconectado");
        assert_eq!(c.replaced_devices.get(OLD).map(String::as_str), Some(NEW));
        assert!(c.adopt_outputs(&now, &present).is_empty());
        assert!(c.validate().is_ok());
    }

    #[test]
    fn reconoce_otro_puerto_pero_no_un_gemelo() {
        let old = usb(OLD, "Auriculares (ROG)", "9&1");
        let moved = usb(NEW, "Auriculares (2- ROG)", "7&5");
        // Otro puerto: acaba de aparecer.
        let mut c = Config::default();
        c.remember_outputs(std::slice::from_ref(&old));
        assert_eq!(
            c.adopt_outputs(std::slice::from_ref(&moved), &[&moved])
                .len(),
            1
        );
        // Dos iguales a la vez y se quita uno: son dos aparatos.
        let mut c = Config::default();
        c.remember_outputs(&[old.clone(), moved.clone()]);
        assert!(
            c.adopt_outputs(std::slice::from_ref(&moved), &[&moved])
                .is_empty()
        );
        // Dos conectados que podrían ser él: no se decide.
        let twin = usb(OTHER, "Auriculares (ROG)", "7&6");
        let mut c = Config::default();
        c.remember_outputs(&[old]);
        let now = [moved, twin];
        assert!(c.adopt_outputs(&now, &[&now[0], &now[1]]).is_empty());
    }

    #[test]
    fn reconoce_los_recordados_antes_de_la_0_9() {
        let mut c = Config::default();
        c.remember_inputs(&[device(OLD, "Micrófono (SC3)")]);
        c.set_input_order(&[OLD.into()]).unwrap();
        let now = [usb(NEW, "Micrófono (SC3)", "9&1")];
        c.remember_inputs(&now);
        assert_eq!(c.adopt_inputs(&now, &[&now[0]]).len(), 1);
        assert_eq!(c.input_order, [NEW]);
        // Deshabilitado no es desaparecido.
        let mut c = Config::default();
        let off = device(OLD, "Micrófono (SC3)");
        c.remember_inputs(std::slice::from_ref(&off));
        assert!(c.adopt_inputs(&now, &[&now[0], &off]).is_empty());
    }

    #[test]
    fn el_orden_se_limpia_y_el_elegido_va_primero() {
        let mut c = Config::default();
        c.set_channel_order("chat", &[OLD.into(), NEW.into(), OLD.to_uppercase()])
            .unwrap();
        assert_eq!(c.channel("chat").unwrap().device_order, [OLD, NEW]);
        c.set_channel_device("chat", Some(NEW.into())).unwrap();
        assert_eq!(c.channel("chat").unwrap().device_order, [NEW, OLD]);
        c.set_channel_device("chat", None).unwrap();
        assert_eq!(
            c.channel("chat").unwrap().device_order,
            [NEW, OLD],
            "se conserva"
        );
        assert!(c.set_channel_order("chat", &["no vale".into()]).is_err());
        // Olvidar el elegido deja al siguiente.
        c.set_channel_device("chat", Some(NEW.into())).unwrap();
        c.remember_outputs(&[device(NEW, "Auriculares")]);
        assert!(c.forget_device(NEW));
        assert_eq!(c.channel("chat").unwrap().device_id.as_deref(), Some(OLD));
        assert!(c.validate().is_ok());
    }

    #[test]
    fn recuerda_y_olvida_dispositivos() {
        let mut c = Config::default();
        let a = device("{0.0.0.00000000}.{a}", "Auriculares");
        let b = device("{0.0.0.00000000}.{b}", "Altavoces");
        assert!(c.remember_outputs(&[a.clone(), b.clone()]));
        assert!(
            !c.remember_outputs(std::slice::from_ref(&a)),
            "desconectar no olvida"
        );
        assert_eq!(c.known_outputs.len(), 2);
        // Cambio de nombre: se pone al día, sin repetir.
        let renamed = device("{0.0.0.00000000}.{A}", "Auriculares nuevos");
        assert!(c.remember_outputs(&[renamed]));
        assert_eq!(c.known_outputs.len(), 2);
        assert_eq!(c.known_outputs[0].name, "Auriculares nuevos");
        // Nombres no válidos no se guardan.
        assert!(!c.remember_outputs(&[device("{0.0.0.00000000}.{c}", "mal\nnombre")]));
        assert!(c.validate().is_ok());
        assert!(c.forget_device("{0.0.0.00000000}.{B}"));
        assert!(!c.forget_device("{0.0.0.00000000}.{b}"));
        assert_eq!(c.known_outputs.len(), 1);
    }

    #[test]
    fn dispositivos_recordados_tienen_tope() {
        let mut c = Config::default();
        for i in 0..MAX_KNOWN_DEVICES {
            c.remember_inputs(&[device(&format!("{{0.0.1.00000000}}.{{{i}}}"), "Micro")]);
        }
        let nuevo = device("{0.0.1.00000000}.{fff}", "Micro nuevo");
        assert!(c.remember_inputs(std::slice::from_ref(&nuevo)));
        assert_eq!(c.known_inputs.len(), MAX_KNOWN_DEVICES);
        assert!(c.known_inputs.contains(&nuevo));
        assert!(
            !c.known_inputs.iter().any(|d| d.id.ends_with("{0}")),
            "se va el más viejo"
        );
        assert!(c.validate().is_ok());
    }

    use super::*;

    // --- volumen efectivo ---

    #[test]
    fn volumen_efectivo_es_el_del_canal() {
        let c = Config::default();
        assert_eq!(c.effective_volume("media"), Some(1.0));
        assert_eq!(c.effective_volume("game"), Some(0.5));
        assert_eq!(c.effective_volume("nada"), None);
    }

    #[test]
    fn silencio_da_cero() {
        let mut c = Config::default();
        c.set_channel_mute("chat", true).unwrap();
        assert_eq!(c.effective_volume("chat"), Some(0.0));
        assert_eq!(c.effective_volume("media"), Some(1.0));
    }

    #[test]
    fn dial_sube_baja_y_silencia_el_canal_marcado() {
        let mut c = Config::default();
        assert_eq!(
            c.dial_step(Some(true)),
            None,
            "sin canal marcado no hace nada"
        );
        assert!(c.set_dial_channel(Some("nada".into())).is_err());
        c.set_dial_channel(Some("game".into())).unwrap(); // 50 %
        assert_eq!(c.dial_step(Some(true)).as_deref(), Some("game"));
        assert!((c.channel("game").unwrap().volume - 0.52).abs() < 1e-6);
        c.dial_step(Some(false));
        c.dial_step(Some(false));
        assert!((c.channel("game").unwrap().volume - 0.48).abs() < 1e-6);
        c.dial_step(None);
        assert!(c.channel("game").unwrap().muted);
        c.dial_step(Some(true));
        assert!(!c.channel("game").unwrap().muted, "subir quita el silencio");
        // Topes.
        c.set_channel_volume("game", 0.99).unwrap();
        c.dial_step(Some(true));
        assert_eq!(c.channel("game").unwrap().volume, 1.0);
        c.set_channel_volume("game", 0.01).unwrap();
        c.dial_step(Some(false));
        assert_eq!(c.channel("game").unwrap().volume, 0.0);
        // Un valor impar va al punto de la rejilla más cercano en esa dirección.
        c.set_channel_volume("game", 0.37).unwrap();
        c.dial_step(Some(true));
        assert!((c.channel("game").unwrap().volume - 0.38).abs() < 1e-6);
        c.set_channel_volume("game", 0.37).unwrap();
        c.dial_step(Some(false));
        assert!((c.channel("game").unwrap().volume - 0.36).abs() < 1e-6);
    }

    #[test]
    fn atajo_del_micro_valida_la_tecla() {
        let mut c = Config::default();
        let hotkey = |key| MicHotkey {
            key,
            ctrl: true,
            alt: false,
            shift: false,
            mode: MicHotkeyMode::Toggle,
            sound: false,
            legacy_osd: None,
        };
        assert!(c.set_mic_hotkey(Some(hotkey(0x4D))).is_ok()); // M
        assert!(c.set_mic_hotkey(Some(hotkey(0x13))).is_ok()); // Pausa
        // Mouse, Ctrl solo, Windows, volumen (dial) y fuera de rango no.
        for bad in [0x01, 0x11, 0x5B, 0xA2, 0xAF, 0xFF, 0x1_0000] {
            assert!(c.set_mic_hotkey(Some(hotkey(bad))).is_err(), "{bad:#x}");
        }
        assert_eq!(
            c.mic_hotkey.map(|h| h.key),
            Some(0x13),
            "un error no cambia nada"
        );
        c.set_mic_hotkey(None).unwrap();
        assert!(c.mic_hotkey.is_none());
        // Uno inválido en el archivo se descarta al cargar.
        c.mic_hotkey = Some(hotkey(0x11));
        assert!(c.drop_invalid_mic_hotkey());
        assert!(c.mic_hotkey.is_none());
        let json = r#"{"key":77,"mode":"pushToTalk","otro":1}"#;
        assert!(serde_json::from_str::<MicHotkey>(json).is_err());
    }

    #[test]
    fn el_aviso_de_la_0_3_pasa_a_la_opcion_general() {
        let json = r#"{"key":77,"ctrl":true,"mode":"toggle","osd":"topCenter"}"#;
        let mut c = Config {
            mic_hotkey: Some(serde_json::from_str(json).unwrap()),
            ..Config::default()
        };
        assert!(c.fold_legacy_osd());
        assert_eq!(c.settings.osd.position, OsdPosition::TopCenter);
        assert!(c.settings.osd.mic);
        assert!(!c.fold_legacy_osd(), "solo una vez");
        let hotkey = serde_json::to_string(&c.mic_hotkey).unwrap();
        assert!(!hotkey.contains("osd"), "ya no se guarda en el atajo");

        let json = r#"{"key":77,"ctrl":true,"mode":"toggle","osd":"off"}"#;
        let mut c = Config {
            mic_hotkey: Some(serde_json::from_str(json).unwrap()),
            ..Config::default()
        };
        assert!(c.fold_legacy_osd());
        assert!(!c.settings.osd.mic);
        assert!(!c.settings.osd.volume, "el aviso nuevo tampoco");
        assert_eq!(c.settings.osd.position, OsdPosition::BottomRight);

        // "off" escrito a mano en la opción general, por la config o la ventana.
        let mut c = Config::default();
        c.settings.osd.position = OsdPosition::Off;
        assert!(c.fold_legacy_osd());
        assert_eq!(c.settings.osd.position, OsdPosition::BottomRight);
        assert!(!c.settings.osd.mic && !c.settings.osd.volume);
        let patch: SettingsPatch =
            serde_json::from_str(r#"{"osd":{"position":"off","mic":true,"volume":true}}"#).unwrap();
        let next = patch.apply(&Settings::default());
        assert_eq!(next.osd.position, OsdPosition::BottomRight);
        assert!(!next.osd.mic && !next.osd.volume);
    }

    #[test]
    fn borrar_el_canal_del_dial_lo_desmarca() {
        let mut c = Config::default();
        c.set_dial_channel(Some("chat".into())).unwrap();
        c.delete_channel("chat").unwrap();
        assert_eq!(c.dial_channel, None);
        c.dial_channel = Some("fantasma".into());
        assert!(c.drop_stale_dial_channel());
        assert_eq!(c.dial_channel, None);
    }

    #[test]
    fn maestro_viejo_pasa_a_los_canales() {
        let json = r##"{"version":1,"master":{"volume":0.4,"muted":false},"channels":[
            {"id":"a","name":"A","icon":"music","color":"#112233","deviceId":null,"volume":0.5,"muted":false}
        ],"assignments":{}}"##;
        let mut c: Config = serde_json::from_str(json).unwrap();
        assert!(c.validate().is_ok());
        assert!(c.fold_legacy_master());
        assert!((c.channels[0].volume - 0.2).abs() < 1e-6);
        assert!(!c.channels[0].muted);
        assert!(!c.fold_legacy_master(), "solo una vez");
        assert!(!serde_json::to_string(&c).unwrap().contains("master"));
    }

    #[test]
    fn maestro_viejo_en_silencio_silencia_los_canales() {
        let mut c = Config {
            legacy_master: Some(LegacyMaster {
                volume: 1.0,
                muted: true,
            }),
            ..Config::default()
        };
        assert!(c.fold_legacy_master());
        assert!(c.channels.iter().all(|ch| ch.muted));
    }

    #[test]
    fn maestro_viejo_no_valido_se_descarta() {
        let mut c = Config {
            legacy_master: Some(LegacyMaster {
                volume: f32::NAN,
                muted: true,
            }),
            ..Config::default()
        };
        let before = c.channels.clone();
        assert!(c.fold_legacy_master());
        assert_eq!(c.channels, before);
    }

    // --- validación de comandos ---

    #[test]
    fn rechaza_volumenes_fuera_de_rango() {
        let mut c = Config::default();
        for v in [-0.01, 1.01, f32::NAN, f32::INFINITY] {
            assert_eq!(
                c.set_channel_volume("game", v),
                Err(ConfigError::InvalidVolume)
            );
        }
        assert!(c.set_channel_volume("game", 0.0).is_ok());
        assert!(c.set_channel_volume("game", 1.0).is_ok());
    }

    #[test]
    fn rechaza_canales_desconocidos() {
        let mut c = Config::default();
        assert!(matches!(
            c.set_channel_volume("x", 0.5),
            Err(ConfigError::UnknownChannel(_))
        ));
        assert!(matches!(
            c.assign("spotify.exe", Some("x")),
            Err(ConfigError::UnknownChannel(_))
        ));
        assert!(matches!(
            c.delete_channel("x"),
            Err(ConfigError::UnknownChannel(_))
        ));
    }

    #[test]
    fn asigna_por_exe_en_minusculas() {
        let mut c = Config::default();
        c.assign("Spotify.EXE", Some("media")).unwrap();
        assert_eq!(
            c.assignments.get("spotify.exe").map(String::as_str),
            Some("media")
        );
        assert_eq!(
            c.assign("spotify.exe", None).unwrap().as_deref(),
            Some("media")
        );
        assert!(c.assignments.is_empty());
        for bad in ["", "  ", r"C:\x\a.exe", "a/b.exe", "a\u{0}.exe", ".."] {
            assert_eq!(
                c.assign(bad, Some("media")),
                Err(ConfigError::InvalidExe),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn valida_nombre_color_e_icono() {
        let mut c = Config::default();
        assert_eq!(
            c.create_channel("", "chat", "#112233"),
            Err(ConfigError::InvalidName)
        );
        assert_eq!(
            c.create_channel(&"x".repeat(33), "chat", "#112233"),
            Err(ConfigError::InvalidName)
        );
        assert!(c.create_channel(&"ñ".repeat(32), "chat", "#112233").is_ok());
        assert_eq!(
            c.create_channel("A", "chat", "112233"),
            Err(ConfigError::InvalidColor)
        );
        assert_eq!(
            c.create_channel("A", "chat", "#12345g"),
            Err(ConfigError::InvalidColor)
        );
        assert_eq!(
            c.create_channel("A", "cohete", "#123456"),
            Err(ConfigError::InvalidIcon)
        );
        let ch = c.create_channel("  Música ", "music", "#ABCDEF").unwrap();
        assert_eq!((ch.name.as_str(), ch.color.as_str()), ("Música", "#abcdef"));
    }

    #[test]
    fn maximo_doce_canales() {
        let mut c = Config::default();
        while c.channels.len() < MAX_CHANNELS {
            c.create_channel("Extra", "star", "#ffffff").unwrap();
        }
        assert_eq!(
            c.create_channel("Uno más", "star", "#ffffff"),
            Err(ConfigError::TooManyChannels)
        );
        let ids: Vec<_> = c.channels.iter().map(|ch| ch.id.clone()).collect();
        let mut sorted = ids.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len(), "ids únicos");
    }

    #[test]
    fn update_no_cambia_nada_si_algo_es_invalido() {
        let mut c = Config::default();
        let before = c.clone();
        let patch = ChannelPatch {
            name: Some("Nuevo".into()),
            color: Some("rojo".into()),
            icon: None,
            auto_kinds: None,
        };
        assert_eq!(
            c.update_channel("chat", patch),
            Err(ConfigError::InvalidColor)
        );
        assert_eq!(c, before);
    }

    #[test]
    fn borrar_canal_libera_sus_apps() {
        let mut c = Config::default();
        c.assign("spotify.exe", Some("media")).unwrap();
        c.assign("discord.exe", Some("chat")).unwrap();
        assert_eq!(
            c.delete_channel("media").unwrap(),
            vec!["spotify.exe".to_string()]
        );
        assert!(!c.assignments.contains_key("spotify.exe"));
        assert!(c.assignments.contains_key("discord.exe"));
        assert!(c.validate().is_ok());
    }

    #[test]
    fn reordenar_exige_permutacion() {
        let mut c = Config::default();
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            c.reorder_channels(&ids(&["media", "game"])),
            Err(ConfigError::InvalidOrder)
        );
        assert_eq!(
            c.reorder_channels(&ids(&["media", "media", "game"])),
            Err(ConfigError::InvalidOrder)
        );
        assert_eq!(
            c.reorder_channels(&ids(&["media", "x", "game"])),
            Err(ConfigError::InvalidOrder)
        );
        c.reorder_channels(&ids(&["media", "chat", "game"]))
            .unwrap();
        assert_eq!(c.channels[0].id, "media");
    }

    #[test]
    fn device_id_con_formato_de_windows() {
        let mut c = Config::default();
        let ok = "{0.0.0.00000000}.{85f0115a-2036-4957-885e-5bfd09e4c829}".to_string();
        assert!(c.set_channel_device("media", Some(ok)).is_ok());
        assert!(c.set_channel_device("media", None).is_ok());
        assert!(
            c.set_channel_device("media", Some(r"..\..\x".into()))
                .is_err()
        );
    }

    // --- carga y guardado ---

    fn temp_store(name: &str) -> ConfigStore {
        let dir = std::env::temp_dir().join(format!("mixer-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        ConfigStore::new(dir)
    }

    #[test]
    fn primera_vez_usa_valores_por_defecto_sin_aviso() {
        let store = temp_store("vacio");
        let loaded = store.load();
        assert_eq!(loaded.config, Config::default());
        assert!(loaded.warning.is_none());
    }

    #[test]
    fn guardado_atomico_y_copia_de_seguridad() {
        let store = temp_store("guardar");
        let mut c = Config::default();
        store.save(&c).unwrap();
        assert!(!store.tmp_path().exists(), "el .tmp se renombra");
        assert!(
            !store.bak_path().exists(),
            "no hay copia anterior la primera vez"
        );

        c.assign("spotify.exe", Some("media")).unwrap();
        store.save(&c).unwrap();
        assert_eq!(store.load().config, c);
        // La copia de seguridad es la versión anterior, válida.
        assert_eq!(read_valid(&store.bak_path()).ok(), Some(Config::default()));
    }

    #[test]
    fn config_danado_usa_el_bak() {
        let store = temp_store("danado");
        let mut c = Config::default();
        c.assign("spotify.exe", Some("media")).unwrap();
        store.save(&c).unwrap();
        store.save(&c).unwrap(); // ahora .bak = c
        fs::write(store.main_path(), b"{\"version\": 1, \"mast").unwrap(); // corte a mitad
        let loaded = store.load();
        assert_eq!(loaded.config, c);
        assert!(loaded.warning.is_some());
        assert_eq!(
            fs::read(store.damaged_path("config.json")).unwrap(),
            b"{\"version\": 1, \"mast",
            "el archivo ilegible se aparta"
        );
    }

    #[test]
    fn config_y_bak_danados_usan_valores_por_defecto() {
        let store = temp_store("todo-danado");
        fs::write(store.main_path(), b"no es json").unwrap();
        fs::write(store.bak_path(), b"{}").unwrap();
        let loaded = store.load();
        assert_eq!(loaded.config, Config::default());
        assert!(loaded.warning.unwrap().contains("config.json.dañado"));
        // Guardar los valores por defecto (dos veces: también pisa el .bak)
        // no toca las copias apartadas.
        store.save(&loaded.config).unwrap();
        store.save(&loaded.config).unwrap();
        assert_eq!(
            fs::read(store.damaged_path("config.json")).unwrap(),
            b"no es json"
        );
        assert_eq!(
            fs::read(store.damaged_path("config.json.bak")).unwrap(),
            b"{}"
        );
    }

    #[test]
    fn config_con_valores_ilegales_se_descarta() {
        let store = temp_store("ilegal");
        let mut c = Config::default();
        c.channels[0].volume = 7.0;
        fs::write(store.main_path(), serde_json::to_vec(&c).unwrap()).unwrap();
        let loaded = store.load();
        assert_eq!(loaded.config, Config::default());
        assert!(loaded.warning.is_some());
    }

    #[test]
    fn no_respalda_un_config_danado() {
        let store = temp_store("no-respaldar");
        let good = Config::default();
        store.save(&good).unwrap();
        store.save(&good).unwrap(); // .bak bueno
        fs::write(store.main_path(), b"basura").unwrap();
        store.save(&good).unwrap(); // no debe copiar "basura" al .bak
        assert_eq!(read_valid(&store.bak_path()).ok(), Some(good));
    }

    #[test]
    fn tmp_a_medias_no_afecta() {
        let store = temp_store("tmp");
        let c = Config::default();
        store.save(&c).unwrap();
        fs::write(store.tmp_path(), b"{\"vers").unwrap(); // apagón antes del rename
        let loaded = store.load();
        assert_eq!(loaded.config, c);
        assert!(loaded.warning.is_none());
    }
    #[test]
    fn sin_config_y_bak_danado_avisa() {
        let store = temp_store("solo-bak-danado");
        fs::write(store.bak_path(), b"basura").unwrap();
        let loaded = store.load();
        assert_eq!(loaded.config, Config::default());
        assert!(loaded.warning.is_some());
    }

    #[test]
    fn sin_config_usa_el_bak() {
        let store = temp_store("solo-bak");
        let mut c = Config::default();
        c.assign("spotify.exe", Some("media")).unwrap();
        fs::write(store.bak_path(), serde_json::to_vec(&c).unwrap()).unwrap();
        let loaded = store.load();
        assert_eq!(loaded.config, c);
        assert!(loaded.warning.is_some());
    }

    #[test]
    fn cambio_parcial_de_ajustes() {
        let current = Settings::default();
        let patch: SettingsPatch = serde_json::from_str(r#"{"theme":"light"}"#).unwrap();
        let next = patch.apply(&current);
        assert_eq!(next.theme, Theme::Light);
        assert_eq!(next.start_with_windows, current.start_with_windows);
        assert!(serde_json::from_str::<SettingsPatch>(r#"{"otro":true}"#).is_err());
    }

    #[test]
    fn ajustes_sin_tema_se_leen_en_oscuro() {
        let s: Settings =
            serde_json::from_str(r#"{"startWithWindows":false,"startMinimized":true}"#).unwrap();
        assert_eq!(s.theme, Theme::Dark);
        assert!(!s.start_with_windows);
        assert!(serde_json::from_str::<Settings>(r#"{"theme":"rosa"}"#).is_err());
    }

    #[test]
    fn config_sin_pending_release_se_lee() {
        // Archivos escritos antes de añadir el campo siguen siendo válidos.
        let json = r##"{"version":1,"master":{"volume":1.0,"muted":false},"channels":[],"assignments":{}}"##;
        let c: Config = serde_json::from_str(json).unwrap();
        assert!(c.pending_release.is_empty());
        assert!(c.validate().is_ok());
    }

    #[test]
    fn asignar_quita_de_pendientes() {
        let mut c = Config::default();
        c.pending_release.insert("spotify.exe".into());
        c.assign("spotify.exe", Some("media")).unwrap();
        assert!(c.pending_release.is_empty());
    }

    #[test]
    fn errores_recortan_textos_largos() {
        let e = ConfigError::UnknownChannel("x".repeat(10_000)).to_string();
        assert!(e.chars().count() < 100);
    }

    fn flat_bands() -> Vec<BandView> {
        let s = crate::voz::VozSettings::from(&voz_dsp::Settings::default());
        s.bands
    }

    #[test]
    fn preajustes_de_voz() {
        let mut c = Config::default();
        let mut bands = flat_bands();
        bands[2].db = 9_999; // se acota a +15 dB
        c.save_voz_preset("  Mi voz ", &bands).unwrap();
        assert_eq!(c.voz_presets.len(), 1);
        assert_eq!(c.voz_presets[0].name, "Mi voz");
        assert_eq!(c.voz_presets[0].bands[2].db, 150);
        c.validate().unwrap();
        // Mismo nombre (sin mirar mayúsculas): reemplaza.
        c.save_voz_preset("MI VOZ", &flat_bands()).unwrap();
        assert_eq!(c.voz_presets.len(), 1);
        assert_eq!(c.voz_presets[0].name, "MI VOZ");
        // Malos: sin nombre, nombre largo, bandas de menos.
        assert_eq!(
            c.save_voz_preset(" ", &bands),
            Err(ConfigError::InvalidPresetName)
        );
        assert_eq!(
            c.save_voz_preset(&"x".repeat(25), &bands),
            Err(ConfigError::InvalidPresetName)
        );
        assert_eq!(
            c.save_voz_preset("Corto", &bands[..3]),
            Err(ConfigError::InvalidBands)
        );
        for i in 1..MAX_PRESETS {
            c.save_voz_preset(&format!("P{i}"), &bands).unwrap();
        }
        assert_eq!(
            c.save_voz_preset("Uno más", &bands),
            Err(ConfigError::TooManyPresets)
        );
        c.delete_voz_preset("P1");
        assert_eq!(c.voz_presets.len(), MAX_PRESETS - 1);
        // En disco, uno tocado a mano hace la config inválida.
        c.voz_presets[0].bands[0].hz = 1;
        assert!(c.validate().is_err());
    }
}
