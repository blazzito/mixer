//! Ajustes de "Mejorar sonido" en una salida, guardados como DWORD en
//! `HKLM\SOFTWARE\Mixer\Sonido\Salidas\{guid}`. Mixer los escribe y el
//! efecto los lee y los acota (nunca confía en lo que encuentra).

use crate::ids;
use crate::settings::{BANDS, Band, FLAT_BANDS, read_bands, write_bands};

/// "Subir volumen", en %: de 100 (igual) a 300 (casi +10 dB).
pub const BOOST_PCT: (u32, u32) = (100, 300);
/// "Protección de oídos": el tope, en dB bajo el máximo (1 = -1 dBFS).
pub const PROTECT_DB: (u32, u32) = (1, 30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SoundSettings {
    /// Interruptor general: apagado, el audio pasa tal cual.
    pub enabled: bool,
    pub eq: bool,
    pub bands: [Band; BANDS],
    /// "Nivelar volumen" (modo noche): baja lo fuerte y sube lo bajito.
    pub level: bool,
    /// 0-100.
    pub level_amount: u32,
    /// "Subir volumen" (potenciador).
    pub boost: bool,
    /// En %, [`BOOST_PCT`].
    pub boost_pct: u32,
    /// "Protección de oídos": nada sale por encima del tope.
    pub protect: bool,
    /// Tope en dB bajo el máximo, [`PROTECT_DB`].
    pub protect_db: u32,
}

impl Default for SoundSettings {
    /// Recién instalado: encendido pero neutro; el usuario elige qué usar.
    fn default() -> Self {
        Self {
            enabled: true,
            eq: false,
            bands: FLAT_BANDS,
            level: false,
            level_amount: 50,
            boost: false,
            boost_pct: 150,
            protect: false,
            protect_db: 6,
        }
    }
}

impl SoundSettings {
    /// Lee los ajustes con `read` (nombre del valor → DWORD, si existe).
    /// Lo que falta toma su valor de siempre; lo que se sale, se acota.
    pub fn read(read: impl Fn(&str) -> Option<u32>) -> Self {
        let d = Self::default();
        let flag = |name: &str, default: bool| read(name).map_or(default, |v| v != 0);
        let num = |name: &str, default: u32| read(name).unwrap_or(default);
        Self {
            enabled: flag(ids::ACTIVE_VALUE, d.enabled),
            eq: flag(ids::EQ_VALUE, d.eq),
            bands: read_bands(&read, d.bands),
            level: flag(ids::LEVEL_VALUE, d.level),
            level_amount: num(ids::LEVEL_AMOUNT_VALUE, d.level_amount),
            boost: flag(ids::BOOST_VALUE, d.boost),
            boost_pct: num(ids::BOOST_PCT_VALUE, d.boost_pct),
            protect: flag(ids::PROTECT_VALUE, d.protect),
            protect_db: num(ids::PROTECT_DB_VALUE, d.protect_db),
        }
        .clamped()
    }

    /// Escribe todos los valores con `write` (nombre, DWORD).
    pub fn write(&self, mut write: impl FnMut(&str, u32)) {
        let s = self.clamped();
        let b = u32::from;
        write(ids::ACTIVE_VALUE, b(s.enabled));
        write(ids::EQ_VALUE, b(s.eq));
        write_bands(&s.bands, &mut write);
        write(ids::LEVEL_VALUE, b(s.level));
        write(ids::LEVEL_AMOUNT_VALUE, s.level_amount);
        write(ids::BOOST_VALUE, b(s.boost));
        write(ids::BOOST_PCT_VALUE, s.boost_pct);
        write(ids::PROTECT_VALUE, b(s.protect));
        write(ids::PROTECT_DB_VALUE, s.protect_db);
    }

    pub fn clamped(self) -> Self {
        Self {
            bands: self.bands.map(Band::clamped),
            level_amount: self.level_amount.min(100),
            boost_pct: self.boost_pct.clamp(BOOST_PCT.0, BOOST_PCT.1),
            protect_db: self.protect_db.clamp(PROTECT_DB.0, PROTECT_DB.1),
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn from(values: &[(&str, u32)]) -> SoundSettings {
        let map: HashMap<&str, u32> = values.iter().copied().collect();
        SoundSettings::read(|name| map.get(name).copied())
    }

    #[test]
    fn sin_valores_son_los_de_siempre() {
        assert_eq!(from(&[]), SoundSettings::default());
    }

    #[test]
    fn acota_lo_que_se_sale() {
        let s = from(&[
            (ids::BOOST_PCT_VALUE, 5_000),
            (ids::PROTECT_DB_VALUE, 0),
            (ids::LEVEL_AMOUNT_VALUE, 900),
        ]);
        assert_eq!(s.boost_pct, BOOST_PCT.1);
        assert_eq!(s.protect_db, PROTECT_DB.0);
        assert_eq!(s.level_amount, 100);
    }

    #[test]
    fn escribir_y_leer_da_lo_mismo() {
        let mut s = SoundSettings {
            eq: true,
            boost: true,
            boost_pct: 220,
            protect: true,
            protect_db: 12,
            ..SoundSettings::default()
        };
        s.bands[0].db = -35;
        let mut map = HashMap::new();
        s.write(|name, value| {
            map.insert(name.to_string(), value);
        });
        assert_eq!(SoundSettings::read(|name| map.get(name).copied()), s);
    }
}
