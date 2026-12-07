//! Puerta de ruido y limitador. Los dos miran el cuadro entero (todos los
//! canales a la vez) para no mover la imagen estéreo, y no reservan memoria.

/// dB a amplitud.
pub fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// Factor por muestra para cambiar `db` decibelios en `seconds`.
fn ramp(rate: f32, db: f32, seconds: f32) -> f32 {
    db_to_gain(db / (seconds * rate).max(1.0))
}

/// Pico de un cuadro; una muestra rara cuenta como silencio.
pub fn peak(frame: &[f32]) -> f32 {
    frame
        .iter()
        .filter(|s| s.is_finite())
        .fold(0.0, |p, s| p.max(s.abs()))
}

/// Cuánto baja la puerta cerrada: -40 dB, no silencio total, que suena a
/// "corte" y deja oír cuándo se abre.
const GATE_FLOOR_DB: f32 = -40.0;
/// Se cierra 6 dB por debajo de donde se abre, para no tartamudear.
const GATE_HYSTERESIS_DB: f32 = 6.0;
const GATE_HOLD_S: f32 = 0.2;
const GATE_OPEN_S: f32 = 0.002;
const GATE_CLOSE_S: f32 = 0.15;
/// El detector de nivel baja 60 dB en este tiempo.
const DETECTOR_FALL_S: f32 = 0.05;

#[derive(Debug, Clone)]
pub struct Gate {
    floor: f32,
    open_level: f32,
    close_level: f32,
    detector_fall: f32,
    open_step: f32,
    close_step: f32,
    hold: u32,
    hold_left: u32,
    level: f32,
    gain: f32,
}

impl Gate {
    pub fn new(rate: f32, threshold_db: f32) -> Self {
        let mut gate = Self {
            floor: db_to_gain(GATE_FLOOR_DB),
            open_level: 0.0,
            close_level: 0.0,
            detector_fall: ramp(rate, -60.0, DETECTOR_FALL_S),
            open_step: ramp(rate, -GATE_FLOOR_DB, GATE_OPEN_S),
            close_step: ramp(rate, GATE_FLOOR_DB, GATE_CLOSE_S),
            hold: (GATE_HOLD_S * rate) as u32,
            hold_left: 0,
            level: 0.0,
            gain: 1.0,
        };
        gate.set_threshold(threshold_db);
        gate
    }

    /// Umbral en dBFS (negativo).
    pub fn set_threshold(&mut self, db: f32) {
        self.open_level = db_to_gain(db);
        self.close_level = db_to_gain(db - GATE_HYSTERESIS_DB);
    }

    /// Abierta del todo y sin memoria.
    pub fn reset(&mut self) {
        self.level = 0.0;
        self.hold_left = 0;
        self.gain = 1.0;
    }

    /// Ganancia para el cuadro cuyo pico es `peak`. Con `on` en falso la
    /// puerta se abre (suavemente) y se queda abierta.
    pub fn gain(&mut self, peak: f32, on: bool) -> f32 {
        self.level = peak.max(self.level * self.detector_fall);
        let open = if !on || self.level >= self.open_level {
            self.hold_left = self.hold;
            true
        } else if self.level >= self.close_level || self.hold_left > 0 {
            self.hold_left = self.hold_left.saturating_sub(1);
            true
        } else {
            false
        };
        self.gain = if open {
            (self.gain * self.open_step).min(1.0)
        } else {
            (self.gain * self.close_step).max(self.floor)
        };
        self.gain
    }
}

/// Techo del limitador: -1 dBFS.
const LIMIT_DB: f32 = -1.0;
const LIMIT_RELEASE_S: f32 = 0.08;

/// Limitador sin anticipación: baja al instante lo que pasaría del techo y
/// vuelve despacio. Último paso de la cadena: nada sale por encima del techo.
#[derive(Debug, Clone)]
pub struct Limiter {
    ceiling: f32,
    release: f32,
    gain: f32,
}

impl Limiter {
    pub fn new(rate: f32) -> Self {
        Self {
            ceiling: db_to_gain(LIMIT_DB),
            // Constante de tiempo de un polo.
            release: 1.0 - (-1.0 / (LIMIT_RELEASE_S * rate).max(1.0)).exp(),
            gain: 1.0,
        }
    }

    pub fn reset(&mut self) {
        self.gain = 1.0;
    }

    /// Limita el cuadro en el sitio.
    pub fn process(&mut self, frame: &mut [f32]) {
        self.gain += (1.0 - self.gain) * self.release;
        let peak = peak(frame);
        if peak * self.gain > self.ceiling {
            self.gain = self.ceiling / peak;
        }
        for sample in frame {
            let s = if sample.is_finite() { *sample } else { 0.0 };
            *sample = (s * self.gain).clamp(-self.ceiling, self.ceiling);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    /// Pasa `seconds` de un nivel constante por la puerta; da la última ganancia.
    fn run(gate: &mut Gate, level: f32, seconds: f32, on: bool) -> f32 {
        let mut g = 0.0;
        for _ in 0..(seconds * RATE) as usize {
            g = gate.gain(level, on);
        }
        g
    }

    #[test]
    fn la_puerta_deja_pasar_la_voz_y_baja_el_silencio() {
        let mut gate = Gate::new(RATE, -50.0);
        assert!(run(&mut gate, db_to_gain(-20.0), 0.1, true) > 0.999);
        // Ruido de fondo a -70 dB: se cierra hasta el suelo (-40 dB).
        let closed = run(&mut gate, db_to_gain(-70.0), 1.0, true);
        assert!(
            (closed - db_to_gain(GATE_FLOOR_DB)).abs() < 1e-4,
            "{closed}"
        );
        // Vuelve la voz: se abre en pocos milisegundos.
        assert!(run(&mut gate, db_to_gain(-20.0), 0.005, true) > 0.999);
    }

    #[test]
    fn la_puerta_espera_antes_de_cerrar() {
        let mut gate = Gate::new(RATE, -50.0);
        run(&mut gate, db_to_gain(-20.0), 0.1, true);
        // Una pausa corta entre palabras no la cierra.
        assert!(run(&mut gate, 0.0, 0.1, true) > 0.999);
    }

    #[test]
    fn apagada_la_puerta_no_baja_nada() {
        let mut gate = Gate::new(RATE, -50.0);
        assert!(run(&mut gate, 0.0, 1.0, false) > 0.999);
    }

    #[test]
    fn el_limitador_no_deja_pasar_del_techo() {
        let mut limiter = Limiter::new(RATE);
        let ceiling = db_to_gain(LIMIT_DB);
        let mut frame = [4.0_f32, -3.0];
        limiter.process(&mut frame);
        assert!(frame.iter().all(|s| s.abs() <= ceiling + 1e-6));
        // Proporción estéreo intacta.
        assert!((frame[0] / frame[1] + 4.0 / 3.0).abs() < 1e-4);
        // Señal baja: pasa igual (cuando la ganancia ya se recuperó).
        for _ in 0..(RATE as usize) {
            let mut quiet = [0.1_f32, -0.1];
            limiter.process(&mut quiet);
        }
        let mut quiet = [0.1_f32, -0.1];
        limiter.process(&mut quiet);
        assert!((quiet[0] - 0.1).abs() < 1e-4);
    }

    #[test]
    fn muestras_raras_no_rompen_la_dinamica() {
        let mut limiter = Limiter::new(RATE);
        let mut frame = [f32::NAN, f32::INFINITY];
        limiter.process(&mut frame);
        assert!(frame.iter().all(|s| s.is_finite()));
        let mut gate = Gate::new(RATE, -50.0);
        assert!(gate.gain(peak(&[f32::NAN]), true).is_finite());
    }
}
