//! "Mejorar voz": el estado del efecto en cada micrófono y su interruptor.
//!
//! El efecto (una DLL que carga el motor de audio de Windows) lo instala el
//! ayudante `mixer-voz-setup.exe`, lo único que pide administrador. Después,
//! Mixer solo cambia sus ajustes en `HKLM\SOFTWARE\Mixer\Voz\Micros\{guid}`,
//! una clave en la que el ayudante dejó que los usuarios cambien valores; el
//! efecto los lee en vivo y los acota.

use std::path::PathBuf;

use serde::Serialize;
use voz_dsp::ids;
use windows_registry::LOCAL_MACHINE;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VozView {
    pub state: VozState,
    /// Supresión de ruido, 0-100 (para el resumen de la tarjeta).
    pub noise: u32,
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
            noise: s.noise,
        },
        None => VozView {
            state: if setup_exe().is_some() {
                VozState::NotInstalled
            } else {
                VozState::Unavailable
            },
            noise: 0,
        },
    }
}

fn settings_key(endpoint_id: &str) -> Option<windows_registry::Key> {
    LOCAL_MACHINE.open(ids::mic_key(endpoint_id)?).ok()
}

/// ¿Tiene el micrófono el efecto puesto en sus `FxProperties`?
fn installed(endpoint_id: &str) -> bool {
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
        return Err("Mejorar voz no está instalado en este micrófono".into());
    }
    let path = ids::mic_key(endpoint_id).ok_or("micrófono inválido")?;
    LOCAL_MACHINE
        .options()
        .access(KEY_QUERY_VALUE | KEY_SET_VALUE)
        .open(path)
        .and_then(|key| key.set_u32(ids::ACTIVE_VALUE, u32::from(enabled)))
        .map_err(|e| format!("no se pudo cambiar Mejorar voz: {e}"))
}

/// El ayudante: junto a Mixer, en `voz\`. En desarrollo, el que compila el
/// espacio de trabajo `voz/`.
pub fn setup_exe() -> Option<PathBuf> {
    let bundled = std::env::current_exe()
        .ok()?
        .parent()?
        .join("voz")
        .join(SETUP_EXE);
    if bundled.is_file() {
        return Some(bundled);
    }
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
    None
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
    fn solo_un_guid_llega_al_ayudante() {
        assert_eq!(
            install_args("{0.0.1.00000000}.{B2157144-bcaf-4a0c-83fd-931251a5f68d}").as_deref(),
            Some("instalar {b2157144-bcaf-4a0c-83fd-931251a5f68d}")
        );
        assert_eq!(install_args("{0.0.1.00000000}.{x} & calc"), None);
        assert_eq!(install_args("\" & calc"), None);
    }

    #[test]
    fn un_microfono_raro_no_tiene_el_efecto() {
        assert!(!installed("no-es-un-id"));
        assert!(set_enabled("no-es-un-id", true).is_err());
    }
}
