//! Ecualizador de 8 bandas (biquads en serie).
//!
//! Al mover una banda en la gráfica, Mixer manda valores nuevos varias veces
//! por segundo; cambiar los coeficientes de golpe haría clics. Así que cada
//! banda avanza hacia su objetivo en cada bloque de audio (~30 ms en total)
//! y solo entonces se recalculan sus coeficientes. Fuera del tiempo real no
//! se reserva nada: los estados son arreglos fijos.

use crate::filter::{Coeffs, Shape, State};
use crate::settings::{BANDS, Band};

/// Fracción del camino que se recorre en cada bloque.
const GLIDE: f32 = 0.3;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Params {
    hz: f32,
    db: f32,
    q: f32,
}

impl Params {
    /// Lo que suena: una banda apagada es una de 0 dB.
    fn of(band: &Band) -> Self {
        Self {
            hz: band.hz as f32,
            db: if band.on { band.db as f32 / 10.0 } else { 0.0 },
            q: band.q as f32 / 100.0,
        }
    }

    /// Un paso hacia `to` (frecuencia y Q en escala logarítmica, como se oye).
    fn glide(self, to: Params) -> Params {
        let log = |a: f32, b: f32| (a.ln() + (b.ln() - a.ln()) * GLIDE).exp();
        let near = |a: f32, b: f32, tol: f32| (a - b).abs() <= tol;
        let next = Params {
            hz: log(self.hz, to.hz),
            db: self.db + (to.db - self.db) * GLIDE,
            q: log(self.q, to.q),
        };
        if near(next.hz, to.hz, to.hz * 0.001)
            && near(next.db, to.db, 0.01)
            && near(next.q, to.q, 0.001)
        {
            to
        } else {
            next
        }
    }
}

#[derive(Debug, Clone)]
struct Slot {
    shape: Shape,
    /// Encendida (para los cortes, que no tienen ganancia que llevar a 0).
    cut_on: bool,
    now: Params,
    target: Params,
    coeffs: Coeffs,
    /// Sin efecto: se salta.
    flat: bool,
}

pub struct Eq {
    rate: f32,
    slots: [Slot; BANDS],
    /// Estado de cada banda y canal: `states[canal][banda]`.
    states: Vec<[State; BANDS]>,
}

impl Eq {
    pub fn new(rate: f32, channels: usize, bands: &[Band; BANDS]) -> Self {
        let slot = |band: &Band| {
            let p = Params::of(band);
            let mut s = Slot {
                shape: band.shape,
                cut_on: band.on,
                now: p,
                target: p,
                coeffs: Coeffs::IDENTITY,
                flat: true,
            };
            s.update(rate);
            s
        };
        Self {
            rate,
            slots: std::array::from_fn(|n| slot(&bands[n])),
            states: vec![[State::default(); BANDS]; channels],
        }
    }

    /// Bandas nuevas: se irán acercando en los próximos bloques.
    pub fn set(&mut self, bands: &[Band; BANDS]) {
        for (slot, band) in self.slots.iter_mut().zip(bands.iter()) {
            if slot.shape != band.shape {
                // Otro tipo de filtro: no hay transición posible.
                slot.shape = band.shape;
                slot.now = Params::of(band);
            }
            slot.cut_on = band.on;
            slot.target = Params::of(band);
        }
    }

    pub fn reset(&mut self) {
        for channel in &mut self.states {
            channel.iter_mut().for_each(State::reset);
        }
    }

    /// Una vez por bloque de audio: avanza las bandas que se están moviendo.
    pub fn tick(&mut self) {
        for slot in &mut self.slots {
            if slot.now != slot.target {
                slot.now = slot.now.glide(slot.target);
            }
            slot.update(self.rate);
        }
    }

    pub fn process_frame(&mut self, frame: &mut [f32]) {
        for (x, states) in frame.iter_mut().zip(self.states.iter_mut()) {
            let mut y = *x;
            for (slot, state) in self.slots.iter().zip(states.iter_mut()) {
                if !slot.flat {
                    y = state.tick(&slot.coeffs, y);
                }
            }
            *x = y;
        }
    }

    /// Respuesta de toda la curva (dB) en `freq`, con los valores actuales.
    pub fn response_db(&self, freq: f32) -> f32 {
        self.slots
            .iter()
            .filter(|s| !s.flat)
            .map(|s| 20.0 * s.coeffs.magnitude(self.rate, freq).max(1e-6).log10())
            .sum()
    }
}

impl Slot {
    fn update(&mut self, rate: f32) {
        let has_gain = self.shape.has_gain();
        self.flat = if has_gain {
            self.now.db.abs() < 0.01
        } else {
            !self.cut_on
        };
        if self.flat {
            return;
        }
        // Una frecuencia que no cabe (p. ej. 20 kHz a 32 kHz) se acerca al
        // máximo posible en vez de fallar.
        let hz = self.now.hz.min(rate * 0.45);
        let db = if has_gain { self.now.db } else { 0.0 };
        match Coeffs::new(self.shape, rate, hz, db, self.now.q) {
            Some(c) => self.coeffs = c,
            None => self.flat = true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::FLAT_BANDS;

    const RATE: f32 = 48_000.0;

    #[test]
    fn plano_no_toca_nada() {
        let mut eq = Eq::new(RATE, 2, &FLAT_BANDS);
        let mut frame = [0.3_f32, -0.7];
        eq.process_frame(&mut frame);
        assert_eq!(frame, [0.3, -0.7]);
        assert!(eq.response_db(1_000.0).abs() < 1e-6);
    }

    #[test]
    fn las_bandas_suman() {
        let mut bands = FLAT_BANDS;
        bands[3].db = 60; // +6 dB a 800 Hz
        bands[6].db = -40; // -4 dB a 6,4 kHz
        let eq = Eq::new(RATE, 1, &bands);
        assert!((eq.response_db(800.0) - 6.0).abs() < 0.3);
        assert!((eq.response_db(6_400.0) + 4.0).abs() < 0.3);
    }

    #[test]
    fn los_cambios_llegan_suaves() {
        let mut eq = Eq::new(RATE, 1, &FLAT_BANDS);
        let mut bands = FLAT_BANDS;
        bands[4].db = 120;
        eq.set(&bands);
        eq.tick();
        let first = eq.response_db(1_600.0);
        assert!(first > 0.5 && first < 11.0, "a medio camino: {first}");
        for _ in 0..50 {
            eq.tick();
        }
        assert!((eq.response_db(1_600.0) - 12.0).abs() < 0.3);
    }

    #[test]
    fn una_banda_apagada_no_suena() {
        let mut bands = FLAT_BANDS;
        bands[2].db = 90;
        bands[2].on = false;
        bands[7] = Band {
            on: false,
            shape: Shape::HighCut,
            hz: 1_000,
            db: 0,
            q: 70,
        };
        let eq = Eq::new(RATE, 1, &bands);
        assert!(eq.response_db(400.0).abs() < 1e-6);
        assert!(eq.response_db(10_000.0).abs() < 1e-6);
    }
}
