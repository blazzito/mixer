//! Ajustes de la cadena de voz, tal como los guarda Mixer en el registro:
//! un DWORD por parámetro (ver [`crate::ids`]).
//!
//! Lo que llega del registro se acota siempre: el efecto nunca confía en él.
//! [`Settings::read`] y [`Settings::write`] son simétricos (Mixer escribe,
//! el efecto lee) y una prueba lo comprueba.

use crate::filter::Shape;
use crate::ids;

pub const MIN_CUTOFF_HZ: u32 = 20;
/// Alto a propósito para la prueba "voz de teléfono", que se nota al oído.
pub const MAX_CUTOFF_HZ: u32 = 4_000;
pub const DEFAULT_CUTOFF_HZ: u32 = 80;

/// Umbral de la puerta, en dB bajo cero (50 = -50 dBFS).
pub const MIN_GATE_DB: u32 = 20;
pub const MAX_GATE_DB: u32 = 80;
pub const DEFAULT_GATE_DB: u32 = 50;
pub const GATE_OPEN_MS: (u32, u32) = (1, 50);
pub const GATE_CLOSE_MS: (u32, u32) = (20, 1_000);

pub const DEFAULT_NOISE: u32 = 80;

/// Ganancia manual, en décimas de dB.
pub const GAIN_DB: (i32, i32) = (-120, 240);
/// Objetivo de la ganancia automática, en dB bajo cero.
pub const GAIN_TARGET: (u32, u32) = (10, 30);

pub const BANDS: usize = 8;
pub const BAND_HZ: (u32, u32) = (20, 20_000);
/// Ganancia de banda, en décimas de dB.
pub const BAND_DB: (i32, i32) = (-150, 150);
/// Q de banda, en centésimas.
pub const BAND_Q: (u32, u32) = (30, 1_000);

/// Bloques cuyo orden se puede cambiar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Block {
    Gate,
    Eq,
    DeEsser,
    Level,
}

impl Block {
    /// Orden recomendado: la puerta mira el ruido antes de que el
    /// ecualizador lo suba; el de-esser antes de que el compresor aplane.
    pub const DEFAULT_ORDER: [Block; 4] = [Block::Gate, Block::Eq, Block::DeEsser, Block::Level];

    fn digit(self) -> u32 {
        match self {
            Block::Gate => 1,
            Block::Eq => 2,
            Block::DeEsser => 3,
            Block::Level => 4,
        }
    }

    fn from_digit(d: u32) -> Option<Self> {
        Self::DEFAULT_ORDER.into_iter().find(|b| b.digit() == d)
    }
}

/// `1234` ↔ el orden. Si no es una permutación de los cuatro, `None`.
pub fn order_from_code(code: u32) -> Option<[Block; 4]> {
    let digits = [code / 1000, code / 100 % 10, code / 10 % 10, code % 10];
    if code > 9999 {
        return None;
    }
    let mut order = [Block::Gate; 4];
    for (slot, d) in order.iter_mut().zip(digits) {
        *slot = Block::from_digit(d)?;
    }
    let all = Block::DEFAULT_ORDER
        .iter()
        .all(|b| order.iter().filter(|o| *o == b).count() == 1);
    all.then_some(order)
}

pub fn order_code(order: [Block; 4]) -> u32 {
    order.iter().fold(0, |code, b| code * 10 + b.digit())
}

/// Una banda del ecualizador (enteros: se guardan tal cual en el registro).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Band {
    pub on: bool,
    pub shape: Shape,
    pub hz: u32,
    /// Décimas de dB.
    pub db: i32,
    /// Centésimas.
    pub q: u32,
}

impl Band {
    const fn flat(shape: Shape, hz: u32) -> Self {
        Self {
            on: true,
            shape,
            hz,
            db: 0,
            q: 100,
        }
    }

    pub(crate) fn clamped(self) -> Self {
        Self {
            hz: self.hz.clamp(BAND_HZ.0, BAND_HZ.1),
            db: self.db.clamp(BAND_DB.0, BAND_DB.1),
            q: self.q.clamp(BAND_Q.0, BAND_Q.1),
            ..self
        }
    }
}

/// Ocho bandas planas repartidas por octavas: la curva empieza recta.
pub const FLAT_BANDS: [Band; BANDS] = [
    Band::flat(Shape::LowShelf, 100),
    Band::flat(Shape::Peak, 200),
    Band::flat(Shape::Peak, 400),
    Band::flat(Shape::Peak, 800),
    Band::flat(Shape::Peak, 1_600),
    Band::flat(Shape::Peak, 3_200),
    Band::flat(Shape::Peak, 6_400),
    Band::flat(Shape::HighShelf, 10_000),
];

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
    pub gate_open_ms: u32,
    pub gate_close_ms: u32,
    pub eq: bool,
    pub bands: [Band; BANDS],
    pub deess: bool,
    /// 0-100.
    pub deess_amount: u32,
    /// "Nivelar voz" (compresor).
    pub level: bool,
    /// 0-100.
    pub level_amount: u32,
    pub gain: bool,
    pub gain_auto: bool,
    /// Ganancia manual, décimas de dB.
    pub gain_db: i32,
    /// Objetivo de la automática, dB bajo cero.
    pub gain_target: u32,
    pub order: [Block; 4],
}

impl Default for Settings {
    /// Recién instalado: encendido, graves a 80 Hz y supresión de ruido. La
    /// puerta empieza apagada porque mal ajustada corta palabras; el resto
    /// apagado o neutro hasta que el usuario elija.
    fn default() -> Self {
        Self {
            enabled: true,
            high_pass: true,
            cutoff_hz: DEFAULT_CUTOFF_HZ,
            noise: DEFAULT_NOISE,
            gate: false,
            gate_db: DEFAULT_GATE_DB,
            gate_open_ms: 2,
            gate_close_ms: 150,
            eq: false,
            bands: FLAT_BANDS,
            deess: false,
            deess_amount: 40,
            level: false,
            level_amount: 50,
            gain: false,
            gain_auto: false,
            gain_db: 0,
            gain_target: 18,
            order: Block::DEFAULT_ORDER,
        }
    }
}

/// DWORD del registro con signo (se guarda en complemento a dos).
pub(crate) fn signed(v: u32) -> i32 {
    v as i32
}

/// Las bandas del ecualizador (`Eq1Hz`…); lo que falta, de `defaults`.
pub(crate) fn read_bands(
    read: &impl Fn(&str) -> Option<u32>,
    defaults: [Band; BANDS],
) -> [Band; BANDS] {
    let mut bands = defaults;
    for (n, band) in bands.iter_mut().enumerate() {
        let field = |f: &str| read(&ids::band_value(n + 1, f));
        *band = Band {
            on: field(ids::BAND_ON).map_or(band.on, |v| v != 0),
            shape: field(ids::BAND_SHAPE)
                .and_then(Shape::from_code)
                .unwrap_or(band.shape),
            hz: field(ids::BAND_HZ).unwrap_or(band.hz),
            db: field(ids::BAND_DB).map_or(band.db, signed),
            q: field(ids::BAND_Q).unwrap_or(band.q),
        };
    }
    bands
}

pub(crate) fn write_bands(bands: &[Band; BANDS], write: &mut impl FnMut(&str, u32)) {
    for (n, band) in bands.iter().enumerate() {
        let mut field = |f: &str, v: u32| write(&ids::band_value(n + 1, f), v);
        field(ids::BAND_ON, u32::from(band.on));
        field(ids::BAND_SHAPE, band.shape.code());
        field(ids::BAND_HZ, band.hz);
        field(ids::BAND_DB, band.db as u32);
        field(ids::BAND_Q, band.q);
    }
}

impl Settings {
    /// Lee los ajustes con `read` (nombre del valor → DWORD, si existe).
    /// Lo que falta toma su valor de siempre; lo que se sale, se acota.
    pub fn read(read: impl Fn(&str) -> Option<u32>) -> Self {
        let d = Self::default();
        let flag = |name: &str, default: bool| read(name).map_or(default, |v| v != 0);
        let num = |name: &str, default: u32| read(name).unwrap_or(default);
        let bands = read_bands(&read, d.bands);
        Self {
            enabled: flag(ids::ACTIVE_VALUE, d.enabled),
            high_pass: flag(ids::HIGH_PASS_VALUE, d.high_pass),
            cutoff_hz: num(ids::CUTOFF_VALUE, d.cutoff_hz),
            noise: num(ids::NOISE_VALUE, d.noise),
            gate: flag(ids::GATE_VALUE, d.gate),
            gate_db: num(ids::GATE_DB_VALUE, d.gate_db),
            gate_open_ms: num(ids::GATE_OPEN_VALUE, d.gate_open_ms),
            gate_close_ms: num(ids::GATE_CLOSE_VALUE, d.gate_close_ms),
            eq: flag(ids::EQ_VALUE, d.eq),
            bands,
            deess: flag(ids::DEESS_VALUE, d.deess),
            deess_amount: num(ids::DEESS_AMOUNT_VALUE, d.deess_amount),
            level: flag(ids::LEVEL_VALUE, d.level),
            level_amount: num(ids::LEVEL_AMOUNT_VALUE, d.level_amount),
            gain: flag(ids::GAIN_VALUE, d.gain),
            gain_auto: flag(ids::GAIN_AUTO_VALUE, d.gain_auto),
            gain_db: read(ids::GAIN_DB_VALUE).map_or(d.gain_db, signed),
            gain_target: num(ids::GAIN_TARGET_VALUE, d.gain_target),
            order: read(ids::ORDER_VALUE)
                .and_then(order_from_code)
                .unwrap_or(d.order),
        }
        .clamped()
    }

    /// Escribe todos los valores con `write` (nombre, DWORD): lo que hace
    /// Mixer al cambiar un ajuste.
    pub fn write(&self, mut write: impl FnMut(&str, u32)) {
        let s = self.clamped();
        let b = u32::from;
        write(ids::ACTIVE_VALUE, b(s.enabled));
        write(ids::HIGH_PASS_VALUE, b(s.high_pass));
        write(ids::CUTOFF_VALUE, s.cutoff_hz);
        write(ids::NOISE_VALUE, s.noise);
        write(ids::GATE_VALUE, b(s.gate));
        write(ids::GATE_DB_VALUE, s.gate_db);
        write(ids::GATE_OPEN_VALUE, s.gate_open_ms);
        write(ids::GATE_CLOSE_VALUE, s.gate_close_ms);
        write(ids::EQ_VALUE, b(s.eq));
        write_bands(&s.bands, &mut write);
        write(ids::DEESS_VALUE, b(s.deess));
        write(ids::DEESS_AMOUNT_VALUE, s.deess_amount);
        write(ids::LEVEL_VALUE, b(s.level));
        write(ids::LEVEL_AMOUNT_VALUE, s.level_amount);
        write(ids::GAIN_VALUE, b(s.gain));
        write(ids::GAIN_AUTO_VALUE, b(s.gain_auto));
        write(ids::GAIN_DB_VALUE, s.gain_db as u32);
        write(ids::GAIN_TARGET_VALUE, s.gain_target);
        write(ids::ORDER_VALUE, order_code(s.order));
    }

    pub fn clamped(self) -> Self {
        Self {
            cutoff_hz: self.cutoff_hz.clamp(MIN_CUTOFF_HZ, MAX_CUTOFF_HZ),
            noise: self.noise.min(100),
            gate_db: self.gate_db.clamp(MIN_GATE_DB, MAX_GATE_DB),
            gate_open_ms: self.gate_open_ms.clamp(GATE_OPEN_MS.0, GATE_OPEN_MS.1),
            gate_close_ms: self.gate_close_ms.clamp(GATE_CLOSE_MS.0, GATE_CLOSE_MS.1),
            bands: self.bands.map(Band::clamped),
            deess_amount: self.deess_amount.min(100),
            level_amount: self.level_amount.min(100),
            gain_db: self.gain_db.clamp(GAIN_DB.0, GAIN_DB.1),
            gain_target: self.gain_target.clamp(GAIN_TARGET.0, GAIN_TARGET.1),
            ..self
        }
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
            (ids::GAIN_DB_VALUE, (-500_i32) as u32),
            ("Eq3Hz", 999_999),
            ("Eq3Db", (-40_i32) as u32),
            ("Eq3Tipo", 99),
            ("Eq3Q", 0),
        ]);
        assert!(!s.enabled);
        assert!(s.high_pass, "cualquier valor distinto de 0 es sí");
        assert_eq!(s.cutoff_hz, MIN_CUTOFF_HZ);
        assert_eq!(s.noise, 100);
        assert!(s.gate);
        assert_eq!(s.gate_db, MAX_GATE_DB);
        assert_eq!(s.gain_db, GAIN_DB.0, "con signo y acotada");
        let band = s.bands[2];
        assert_eq!(band.hz, BAND_HZ.1);
        assert_eq!(band.db, -40);
        assert_eq!(
            band.shape, FLAT_BANDS[2].shape,
            "tipo inválido: el de siempre"
        );
        assert_eq!(band.q, BAND_Q.0);
    }

    #[test]
    fn lo_que_escribe_mixer_es_lo_que_lee_el_efecto() {
        let mut s = Settings {
            enabled: false,
            gate: true,
            gate_db: 33,
            eq: true,
            deess: true,
            deess_amount: 77,
            level: true,
            gain: true,
            gain_auto: true,
            gain_db: -55,
            order: [Block::Level, Block::Gate, Block::DeEsser, Block::Eq],
            ..Settings::default()
        };
        s.bands[4] = Band {
            on: false,
            shape: Shape::HighCut,
            hz: 12_345,
            db: -87,
            q: 250,
        };
        let mut map = HashMap::new();
        s.write(|name, value| {
            map.insert(name.to_string(), value);
        });
        assert_eq!(Settings::read(|name| map.get(name).copied()), s);
    }

    #[test]
    fn el_orden_debe_tener_los_cuatro_bloques() {
        assert_eq!(order_from_code(1234), Some(Block::DEFAULT_ORDER));
        assert_eq!(
            order_from_code(4321),
            Some([Block::Level, Block::DeEsser, Block::Eq, Block::Gate])
        );
        for bad in [0, 1123, 1235, 12345, 999, u32::MAX] {
            assert_eq!(order_from_code(bad), None, "{bad}");
        }
        assert_eq!(order_code(Block::DEFAULT_ORDER), 1234);
    }
}
