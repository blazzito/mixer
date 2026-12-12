//! "Mejorar sonido": el estado del efecto en cada salida y sus ajustes.
//!
//! Igual que "Mejorar voz" (ver `voz.rs`): el ayudante, lo único que pide
//! administrador, instala el efecto en el hueco de punto final (EFX) de la
//! salida. Después Mixer solo cambia sus ajustes en
//! `HKLM\SOFTWARE\Mixer\Sonido\Salidas\{guid}`, una clave en la que el
//! ayudante dejó que los usuarios cambien valores; el efecto los lee en
//! vivo y los acota.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use voz_dsp::SoundSettings;
use voz_dsp::ids;
use voz_dsp::settings::{BANDS, Band};
use windows_registry::LOCAL_MACHINE;
use crate::tr;

use crate::voz::{BandView, VozState};

const RENDER: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render";
/// Donde el ayudante pone el efecto (moderno o en lista).
const FX_SLOTS: [&str; 2] = [
    "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},7",
    "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},15",
];
const KEY_QUERY_VALUE: u32 = 0x0001;
const KEY_SET_VALUE: u32 = 0x0002;

/// Una salida con su estado de Mejorar sonido, para Configuración.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundView {
    pub state: VozState,
    /// Sus ajustes si está instalado.
    pub settings: Option<SoundSettingsView>,
}

/// Estado del efecto en la salida `endpoint_id`.
pub fn view(endpoint_id: &str) -> SoundView {
    let settings = settings_key(endpoint_id)
        .filter(|_| installed(endpoint_id))
        .map(|key| SoundSettings::read(|name| key.get_u32(name).ok()));
    match settings {
        Some(s) => SoundView {
            state: if s.enabled {
                VozState::On
            } else {
                VozState::Off
            },
            settings: Some(SoundSettingsView::from(&s)),
        },
        None => SoundView {
            state: if crate::voz::setup_exe().is_some() {
                VozState::NotInstalled
            } else {
                VozState::Unavailable
            },
            settings: None,
        },
    }
}

fn settings_key(endpoint_id: &str) -> Option<windows_registry::Key> {
    LOCAL_MACHINE.open(ids::output_key(endpoint_id)?).ok()
}

/// ¿Tiene la salida el efecto puesto en sus `FxProperties`?
pub(crate) fn installed(endpoint_id: &str) -> bool {
    let Some(guid) = ids::mic_guid(endpoint_id) else {
        return false;
    };
    let Ok(fx) = LOCAL_MACHINE.open(format!(r"{RENDER}\{guid}\FxProperties")) else {
        return false;
    };
    FX_SLOTS.iter().any(|slot| {
        let single = fx.get_string(slot).ok().into_iter();
        let list = fx.get_multi_string(slot).unwrap_or_default().into_iter();
        single
            .chain(list)
            .any(|v| v.eq_ignore_ascii_case(ids::SOUND_CLSID))
    })
}

/// Todos los ajustes de "Mejorar sonido" de una salida, para el panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SoundSettingsView {
    pub enabled: bool,
    pub eq: bool,
    pub bands: Vec<BandView>,
    pub level: bool,
    pub level_amount: u32,
    pub boost: bool,
    pub boost_pct: u32,
    pub protect: bool,
    pub protect_db: u32,
}

impl From<&SoundSettings> for SoundSettingsView {
    fn from(s: &SoundSettings) -> Self {
        Self {
            enabled: s.enabled,
            eq: s.eq,
            bands: s.bands.iter().map(BandView::from).collect(),
            level: s.level,
            level_amount: s.level_amount,
            boost: s.boost,
            boost_pct: s.boost_pct,
            protect: s.protect,
            protect_db: s.protect_db,
        }
    }
}

impl TryFrom<&SoundSettingsView> for SoundSettings {
    type Error = String;

    /// Valida la forma (8 bandas) y acota los valores: lo que llega de la
    /// interfaz nunca se usa tal cual.
    fn try_from(v: &SoundSettingsView) -> Result<Self, String> {
        let bands: [BandView; BANDS] = v
            .bands
            .clone()
            .try_into()
            .map_err(|_| format!("el ecualizador debe tener {BANDS} bandas"))?;
        Ok(SoundSettings {
            enabled: v.enabled,
            eq: v.eq,
            bands: bands.map(|b| Band::from(&b)),
            level: v.level,
            level_amount: v.level_amount,
            boost: v.boost,
            boost_pct: v.boost_pct,
            protect: v.protect,
            protect_db: v.protect_db,
        }
        .clamped())
    }
}

/// Los ajustes de la salida (si tiene el efecto).
pub fn settings(endpoint_id: &str) -> Result<SoundSettingsView, String> {
    if !installed(endpoint_id) {
        return Err(tr!(
            "Mejorar sonido no está instalado en esta salida",
            "Enhance sound isn't installed on this output"
        )
        .into());
    }
    let key = settings_key(endpoint_id).ok_or("no se pudieron leer los ajustes")?;
    Ok((&SoundSettings::read(|name| key.get_u32(name).ok())).into())
}

/// Guarda los ajustes: solo escribe los valores que cambian (al arrastrar un
/// deslizador llegan muchas veces por segundo). El efecto los toma en vivo.
pub fn set_settings(endpoint_id: &str, new: &SoundSettingsView) -> Result<(), String> {
    let new = SoundSettings::try_from(new)?;
    if !installed(endpoint_id) {
        return Err(tr!(
            "Mejorar sonido no está instalado en esta salida",
            "Enhance sound isn't installed on this output"
        )
        .into());
    }
    let path = ids::output_key(endpoint_id).ok_or("salida inválida")?;
    let key = LOCAL_MACHINE
        .options()
        .access(KEY_QUERY_VALUE | KEY_SET_VALUE)
        .open(path)
        .map_err(|e| format!("no se pudieron abrir los ajustes: {e}"))?;
    let mut saved = BTreeMap::new();
    SoundSettings::read(|name| key.get_u32(name).ok()).write(|name, value| {
        saved.insert(name.to_string(), value);
    });
    let mut failed = None;
    new.write(|name, value| {
        let stored = key.get_u32(name).ok();
        if (saved.get(name) != Some(&value) || stored.is_none())
            && let Err(e) = key.set_u32(name, value)
        {
            failed = Some(format!("no se pudo guardar {name}: {e}"));
        }
    });
    failed.map_or(Ok(()), Err)
}

/// Las medidas de ahora de la salida (mientras el panel está abierto);
/// `None` mientras no lleguen (el efecto aún no vio el aviso o no suena
/// nada). Se apagan con `voz::stop_meters`.
pub fn meters(endpoint_id: &str) -> Result<Option<crate::voz::MetersView>, String> {
    let key = ids::output_key(endpoint_id).ok_or("salida inválida")?;
    let share = ids::sound_share_name(endpoint_id).ok_or("salida inválida")?;
    crate::voz::watch_meters(endpoint_id, &key, &share, || {
        installed(endpoint_id)
            .then_some(())
            .ok_or_else(|| {
                tr!(
                    "Mejorar sonido no está instalado en esta salida",
                    "Enhance sound isn't installed on this output"
                )
                .to_string()
            })
    })
}

/// Argumentos del ayudante para instalar en esa salida. Solo un GUID
/// validado llega a la línea de órdenes.
pub fn install_args(endpoint_id: &str) -> Option<String> {
    Some(format!("instalar-salida {}", ids::mic_guid(endpoint_id)?))
}

/// Argumentos del ayudante para quitar el efecto de esa salida.
pub fn remove_args(endpoint_id: &str) -> Option<String> {
    Some(format!("quitar-salida {}", ids::mic_guid(endpoint_id)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_un_guid_llega_al_ayudante() {
        assert_eq!(
            install_args("{0.0.0.00000000}.{1D09C9D1-327a-41c1-9615-b9a946945026}").as_deref(),
            Some("instalar-salida {1d09c9d1-327a-41c1-9615-b9a946945026}")
        );
        assert_eq!(install_args("{0.0.0.00000000}.{x} & calc"), None);
        assert_eq!(remove_args("\" & calc"), None);
    }

    #[test]
    fn los_ajustes_van_y_vuelven_y_se_validan() {
        let mut s = SoundSettings {
            boost: true,
            boost_pct: 250,
            ..SoundSettings::default()
        };
        s.bands[0].db = 60;
        let view = SoundSettingsView::from(&s);
        assert_eq!(SoundSettings::try_from(&view).unwrap(), s);
        let mut short = view.clone();
        short.bands.pop();
        assert!(SoundSettings::try_from(&short).is_err());
        let mut wild = view;
        wild.boost_pct = 9_999;
        wild.protect_db = 0;
        let fixed = SoundSettings::try_from(&wild).unwrap();
        assert_eq!(fixed.boost_pct, voz_dsp::sound::BOOST_PCT.1);
        assert_eq!(fixed.protect_db, voz_dsp::sound::PROTECT_DB.0);
    }

    #[test]
    fn una_salida_rara_no_tiene_el_efecto() {
        assert!(!installed("no-es-un-id"));
        assert!(settings("no-es-un-id").is_err());
    }
}
