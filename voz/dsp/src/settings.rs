//! Ajustes de la cadena de voz, tal como los guarda Mixer en el registro.
//!
//! Lo que llega del registro se acota siempre: el efecto nunca confía en él.
//! Para pasarlos al hilo de tiempo real sin bloqueos, caben en un `u64`
//! ([`Settings::pack`]) que se guarda en un atómico.

use crate::ids;

pub const MIN_CUTOFF_HZ: u32 = 20;
/// Alto a propósito para la prueba "voz de teléfono", que se nota al oído.
pub const MAX_CUTOFF_HZ: u32 = 4_000;
pub const DEFAULT_CUTOFF_HZ: u32 = 80;

/// Umbral de la puerta, en dB bajo cero (50 = -50 dBFS).
pub const MIN_GATE_DB: u32 = 20;
pub const MAX_GATE_DB: u32 = 80;
pub const DEFAULT_GATE_DB: u32 = 50;

pub const DEFAULT_NOISE: u32 = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// Interruptor general: apagado, el audio pasa tal cual.
    pub enabled: bool,
    /// Filtro de graves.
    pub high_pass: bool,
    pub cutoff_hz: u32,
    /// Supresión de ruido, de 0 (nada) a 100 (toda).
    pub noise: u32,
    /// Puerta de ruido.
    pub gate: bool,
    /// Umbral de la puerta en dB bajo cero.
    pub gate_db: u32,
}

impl Default for Settings {
    /// Recién instalado: encendido, graves a 80 Hz y supresión de ruido. La
    /// puerta empieza apagada porque mal ajustada corta palabras.
    fn default() -> Self {
        Self {
            enabled: true,
            high_pass: true,
            cutoff_hz: DEFAULT_CUTOFF_HZ,
            noise: DEFAULT_NOISE,
            gate: false,
            gate_db: DEFAULT_GATE_DB,
        }
    }
}

impl Settings {
    /// Lee los ajustes con `read` (nombre del valor → DWORD, si existe).
    /// Lo que falta toma su valor de siempre; lo que se sale, se acota.
    pub fn read(read: impl Fn(&str) -> Option<u32>) -> Self {
        let base = Self::default();
        let flag = |name: &str, default: bool| read(name).map_or(default, |v| v != 0);
        Self {
            enabled: flag(ids::ACTIVE_VALUE, base.enabled),
            high_pass: flag(ids::HIGH_PASS_VALUE, base.high_pass),
            cutoff_hz: read(ids::CUTOFF_VALUE).unwrap_or(base.cutoff_hz),
            noise: read(ids::NOISE_VALUE).unwrap_or(base.noise),
            gate: flag(ids::GATE_VALUE, base.gate),
            gate_db: read(ids::GATE_DB_VALUE).unwrap_or(base.gate_db),
        }
        .clamped()
    }

    pub fn clamped(self) -> Self {
        Self {
            cutoff_hz: self.cutoff_hz.clamp(MIN_CUTOFF_HZ, MAX_CUTOFF_HZ),
            noise: self.noise.min(100),
            gate_db: self.gate_db.clamp(MIN_GATE_DB, MAX_GATE_DB),
            ..self
        }
    }

    /// Todo en un `u64`, para un atómico. Bits: 0 encendido, 1 graves,
    /// 2-14 corte, 15-21 ruido, 22 puerta, 23-29 umbral.
    pub fn pack(self) -> u64 {
        let s = self.clamped();
        u64::from(s.enabled)
            | u64::from(s.high_pass) << 1
            | u64::from(s.cutoff_hz) << 2
            | u64::from(s.noise) << 15
            | u64::from(s.gate) << 22
            | u64::from(s.gate_db) << 23
    }

    pub fn unpack(bits: u64) -> Self {
        let field = |shift: u32, width: u32| ((bits >> shift) & ((1 << width) - 1)) as u32;
        Self {
            enabled: field(0, 1) != 0,
            high_pass: field(1, 1) != 0,
            cutoff_hz: field(2, 13),
            noise: field(15, 7),
            gate: field(22, 1) != 0,
            gate_db: field(23, 7),
        }
        .clamped()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn from(values: &[(&str, u32)]) -> Settings {
        let map: HashMap<&str, u32> = values.iter().copied().collect();
        Settings::read(|name| map.get(name).copied())
    }

    #[test]
    fn sin_nada_guardado_usa_lo_de_siempre() {
        assert_eq!(from(&[]), Settings::default());
    }

    #[test]
    fn lee_y_acota() {
        let s = from(&[
            (ids::ACTIVE_VALUE, 0),
            (ids::HIGH_PASS_VALUE, 7),
            (ids::CUTOFF_VALUE, 0),
            (ids::NOISE_VALUE, 500),
            (ids::GATE_VALUE, 1),
            (ids::GATE_DB_VALUE, u32::MAX),
        ]);
        assert!(!s.enabled);
        assert!(s.high_pass, "cualquier valor distinto de 0 es sí");
        assert_eq!(s.cutoff_hz, MIN_CUTOFF_HZ);
        assert_eq!(s.noise, 100);
        assert!(s.gate);
        assert_eq!(s.gate_db, MAX_GATE_DB);
    }

    #[test]
    fn cabe_en_un_u64_de_ida_y_vuelta() {
        let all = [
            Settings::default(),
            Settings {
                enabled: false,
                high_pass: false,
                cutoff_hz: MAX_CUTOFF_HZ,
                noise: 0,
                gate: true,
                gate_db: MIN_GATE_DB,
            },
            Settings {
                cutoff_hz: MIN_CUTOFF_HZ,
                noise: 100,
                gate_db: MAX_GATE_DB,
                ..Settings::default()
            },
        ];
        for s in all {
            assert_eq!(Settings::unpack(s.pack()), s);
        }
        // Basura en el atómico: sale algo válido igual.
        let junk = Settings::unpack(u64::MAX);
        assert_eq!(junk, junk.clamped());
    }
}
