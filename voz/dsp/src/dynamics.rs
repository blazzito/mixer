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
/// El detector de nivel baja 60 dB en este tiempo.
const DETECTOR_FALL_S: f32 = 0.05;

#[derive(Debug, Clone)]
pub struct Gate {
    rate: f32,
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
            rate,
            floor: db_to_gain(GATE_FLOOR_DB),
            open_level: 0.0,
            close_level: 0.0,
            detector_fall: ramp(rate, -60.0, DETECTOR_FALL_S),
            open_step: 1.0,
            close_step: 1.0,
            hold: (GATE_HOLD_S * rate) as u32,
            hold_left: 0,
            level: 0.0,
            gain: 1.0,
        };
        gate.set_threshold(threshold_db);
        gate.set_times(2.0, 150.0);
        gate
    }

    /// Cuánto tarda en abrirse y en cerrarse del todo, en milisegundos.
    pub fn set_times(&mut self, open_ms: f32, close_ms: f32) {
        self.open_step = ramp(self.rate, -GATE_FLOOR_DB, open_ms.max(0.1) / 1000.0);
        self.close_step = ramp(self.rate, GATE_FLOOR_DB, close_ms.max(1.0) / 1000.0);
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

/// dB de una amplitud (con suelo, para no dar -infinito).
pub fn gain_to_db(gain: f32) -> f32 {
    20.0 * gain.max(1e-6).log10()
}

/// Coeficiente de un polo para una constante de tiempo de `seconds`.
fn pole(rate: f32, seconds: f32) -> f32 {
    1.0 - (-1.0 / (seconds * rate).max(1.0)).exp()
}

/// "Nivelar voz": compresor con rodilla suave y ganancia de compensación
/// automática. `amount` (0-1) lo hace más firme: baja el umbral y sube la
/// proporción.
#[derive(Debug, Clone)]
pub struct Compressor {
    threshold: f32,
    ratio: f32,
    makeup: f32,
    detect: f32,
    attack: f32,
    release: f32,
    power: f32,
    reduction: f32,
}

/// Ancho de la rodilla suave, en dB.
const KNEE_DB: f32 = 6.0;

impl Compressor {
    pub fn new(rate: f32, amount: f32) -> Self {
        let mut c = Self {
            threshold: 0.0,
            ratio: 1.0,
            makeup: 0.0,
            detect: pole(rate, 0.01),
            attack: pole(rate, 0.005),
            release: pole(rate, 0.15),
            power: 0.0,
            reduction: 0.0,
        };
        c.set_amount(amount);
        c
    }

    pub fn set_amount(&mut self, amount: f32) {
        let a = amount.clamp(0.0, 1.0);
        self.threshold = -16.0 - 14.0 * a;
        self.ratio = 1.5 + 4.5 * a;
        // La mitad de lo que se baja en el umbral: más parejo sin subir el
        // ruido de fondo.
        self.makeup = -self.threshold * (1.0 - 1.0 / self.ratio) * 0.5;
    }

    pub fn reset(&mut self) {
        self.power = 0.0;
        self.reduction = 0.0;
    }

    /// Reducción estática (dB, positiva) para un nivel en dB.
    fn curve(&self, level_db: f32) -> f32 {
        let over = level_db - self.threshold;
        let slope = 1.0 - 1.0 / self.ratio;
        if over <= -KNEE_DB / 2.0 {
            0.0
        } else if over >= KNEE_DB / 2.0 {
            over * slope
        } else {
            (over + KNEE_DB / 2.0).powi(2) / (2.0 * KNEE_DB) * slope
        }
    }

    /// Ganancia para un cuadro, mirando la media de sus canales al cuadrado.
    pub fn gain(&mut self, frame: &[f32]) -> f32 {
        let square = frame.iter().map(|s| s * s).fold(0.0, f32::max);
        let square = if square.is_finite() { square } else { 0.0 };
        self.power += (square - self.power) * self.detect;
        let level_db = 10.0 * self.power.max(1e-12).log10();
        let target = self.curve(level_db);
        let coef = if target > self.reduction {
            self.attack
        } else {
            self.release
        };
        self.reduction += (target - self.reduction) * coef;
        db_to_gain(self.makeup - self.reduction)
    }
}

/// Frecuencia donde empieza el "siseo" de las eses.
const DEESS_HZ: f32 = 5_500.0;

/// De-esser: cuando los agudos (por encima de ~5,5 kHz) dominan sobre el
/// resto, que es lo que pasa en las "s" y "ch", baja la señal ese instante.
/// La voz normal casi no tiene energía ahí y sale exactamente igual.
///
/// Baja la señal entera y no solo los agudos: separar bandas con un filtro
/// sencillo las desfasa y al recombinarlas cambiaría también la voz.
#[derive(Debug, Clone)]
pub struct DeEsser {
    coeffs: crate::filter::Coeffs,
    states: Vec<crate::filter::State>,
    threshold: f32,
    floor: f32,
    strength: f32,
    detect: f32,
    attack: f32,
    release: f32,
    high_power: f32,
    full_power: f32,
    gain: f32,
}

impl DeEsser {
    /// `None` si la frecuencia de muestreo es demasiado baja para tener
    /// agudos de eses (menos de ~12 kHz).
    pub fn new(rate: f32, channels: usize, amount: f32) -> Option<Self> {
        let coeffs = crate::filter::Coeffs::high_pass(rate, DEESS_HZ)?;
        let mut d = Self {
            coeffs,
            states: vec![crate::filter::State::default(); channels],
            threshold: 1.0,
            floor: 1.0,
            strength: 1.0,
            detect: pole(rate, 0.002),
            attack: pole(rate, 0.001),
            release: pole(rate, 0.06),
            high_power: 0.0,
            full_power: 0.0,
            gain: 1.0,
        };
        d.set_amount(amount);
        Some(d)
    }

    pub fn set_amount(&mut self, amount: f32) {
        let a = amount.clamp(0.0, 1.0);
        // Proporción de energía en agudos a partir de la que se actúa.
        self.threshold = 0.55 - 0.3 * a;
        self.floor = db_to_gain(-4.0 - 8.0 * a);
        self.strength = 1.0 + 2.0 * a;
    }

    pub fn reset(&mut self) {
        self.states.iter_mut().for_each(crate::filter::State::reset);
        self.high_power = 0.0;
        self.full_power = 0.0;
        self.gain = 1.0;
    }

    pub fn process(&mut self, frame: &mut [f32]) {
        let mut high_sq = 0.0_f32;
        let mut full_sq = 0.0_f32;
        for (x, state) in frame.iter_mut().zip(self.states.iter_mut()) {
            if !x.is_finite() {
                *x = 0.0;
            }
            let h = state.tick(&self.coeffs, *x);
            high_sq = high_sq.max(h * h);
            full_sq = full_sq.max(*x * *x);
        }
        let finite = |v: f32| if v.is_finite() { v } else { 0.0 };
        self.high_power += (finite(high_sq) - self.high_power) * self.detect;
        self.full_power += (finite(full_sq) - self.full_power) * self.detect;
        let share = (self.high_power / self.full_power.max(1e-10)).sqrt();
        let target = if share > self.threshold && self.full_power > 1e-7 {
            (self.threshold / share).powf(self.strength).max(self.floor)
        } else {
            1.0
        };
        let coef = if target < self.gain {
            self.attack
        } else {
            self.release
        };
        self.gain += (target - self.gain) * coef;
        if self.gain < 1.0 {
            frame.iter_mut().for_each(|x| *x *= self.gain);
        }
    }
}

/// Ganancia final. Manual: fija y suave al cambiarla. Automática: lleva la
/// voz hacia un nivel objetivo, despacio (6 dB por segundo como mucho) y
/// solo mientras hay voz, para no subir el ruido en los silencios.
#[derive(Debug, Clone)]
pub struct Gain {
    auto: bool,
    manual_db: f32,
    target_db: f32,
    current_db: f32,
    smooth: f32,
    measure: f32,
    power: f32,
    step_db: f32,
}

/// Nivel a partir del que se considera que hay voz.
const VOICE_DB: f32 = -45.0;
/// Límites de la ganancia automática.
const AUTO_DB: (f32, f32) = (-10.0, 20.0);

impl Gain {
    pub fn new(rate: f32) -> Self {
        Self {
            auto: false,
            manual_db: 0.0,
            target_db: -18.0,
            current_db: 0.0,
            smooth: pole(rate, 0.02),
            measure: pole(rate, 0.3),
            power: 0.0,
            step_db: 6.0 / rate,
        }
    }

    pub fn set(&mut self, auto: bool, manual_db: f32, target_db: f32) {
        self.auto = auto;
        self.manual_db = manual_db;
        self.target_db = target_db;
    }

    pub fn reset(&mut self) {
        self.power = 0.0;
    }

    /// Ganancia (dB) que se está aplicando: para el medidor.
    pub fn current_db(&self) -> f32 {
        self.current_db
    }

    pub fn process(&mut self, frame: &mut [f32]) {
        if self.auto {
            let square = frame.iter().map(|s| s * s).fold(0.0, f32::max);
            let square = if square.is_finite() { square } else { 0.0 };
            self.power += (square - self.power) * self.measure;
            let level = 10.0 * self.power.max(1e-12).log10();
            if level > VOICE_DB {
                // `level` es antes de esta ganancia.
                let wanted = (self.target_db - level).clamp(AUTO_DB.0, AUTO_DB.1);
                let delta = (wanted - self.current_db).clamp(-self.step_db, self.step_db);
                self.current_db += delta;
            }
        } else {
            self.current_db += (self.manual_db - self.current_db) * self.smooth;
        }
        let g = db_to_gain(self.current_db);
        for x in frame.iter_mut() {
            *x *= g;
        }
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

    /// Otro techo (amplitud, de 0 a 1). Lo que ya sonaba por encima baja
    /// al instante en el cuadro siguiente.
    pub fn set_ceiling(&mut self, ceiling: f32) {
        if ceiling.is_finite() && ceiling > 0.0 {
            self.ceiling = ceiling.min(1.0);
        }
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

    fn sine(freq: f32, seconds: f32, amplitude: f32) -> Vec<f32> {
        (0..(seconds * RATE) as usize)
            .map(|n| amplitude * (2.0 * std::f32::consts::PI * freq * n as f32 / RATE).sin())
            .collect()
    }

    fn tail_peak(samples: &[f32]) -> f32 {
        samples[samples.len() / 2..]
            .iter()
            .fold(0.0, |p, s| p.max(s.abs()))
    }

    #[test]
    fn nivelar_baja_lo_fuerte_y_respeta_lo_suave() {
        let mut comp = Compressor::new(RATE, 1.0);
        let run = |comp: &mut Compressor, amplitude: f32| {
            let mut out = sine(500.0, 1.0, amplitude);
            for x in out.iter_mut() {
                let g = comp.gain(&[*x]);
                *x *= g;
            }
            gain_to_db(tail_peak(&out))
        };
        // De -3 dB y de -23 dB (20 dB de diferencia) a mucho menos.
        let loud = run(&mut comp, db_to_gain(-3.0));
        comp.reset();
        let soft = run(&mut comp, db_to_gain(-23.0));
        assert!(loud - soft < 12.0, "fuerte {loud}, suave {soft}");
        // Muy suave (bajo el umbral): solo la compensación.
        comp.reset();
        let quiet = run(&mut comp, db_to_gain(-50.0));
        assert!((quiet - (-50.0 + comp.makeup)).abs() < 0.5, "{quiet}");
    }

    #[test]
    fn el_de_esser_baja_las_eses_y_no_la_voz() {
        let mut deesser = DeEsser::new(RATE, 1, 1.0).unwrap();
        let mut voice = sine(300.0, 1.0, 0.5);
        let original = voice.clone();
        for x in voice.iter_mut() {
            let mut f = [*x];
            deesser.process(&mut f);
            *x = f[0];
        }
        // Después del arranque y su recuperación (el golpe inicial sí tiene
        // agudos).
        let skip = (RATE * 0.5) as usize;
        let worst = voice[skip..]
            .iter()
            .zip(original[skip..].iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(worst < 1e-3, "la voz no cambia: {worst}");

        deesser.reset();
        let mut ess = sine(8_000.0, 1.0, 0.5);
        for x in ess.iter_mut() {
            let mut f = [*x];
            deesser.process(&mut f);
            *x = f[0];
        }
        assert!(gain_to_db(tail_peak(&ess)) < gain_to_db(0.5) - 6.0);
    }

    #[test]
    fn ganancia_automatica_sube_la_voz_baja_y_no_el_silencio() {
        let mut gain = Gain::new(RATE);
        gain.set(true, 0.0, -18.0);
        let mut quiet = sine(300.0, 6.0, db_to_gain(-33.0));
        for x in quiet.iter_mut() {
            let mut f = [*x];
            gain.process(&mut f);
            *x = f[0];
        }
        // El nivel medio de un seno es su pico -3 dB: el pico va a -15.
        let out = gain_to_db(tail_peak(&quiet));
        assert!((out - (-15.0)).abs() < 1.5, "{out}");

        let mut fresh = Gain::new(RATE);
        fresh.set(true, 0.0, -18.0);
        let mut hiss = vec![db_to_gain(-70.0); RATE as usize];
        for x in hiss.iter_mut() {
            let mut f = [*x];
            fresh.process(&mut f);
        }
        assert_eq!(fresh.current_db(), 0.0, "el ruido no se sube");
    }

    #[test]
    fn ganancia_manual() {
        let mut gain = Gain::new(RATE);
        gain.set(false, 6.0, -18.0);
        let mut x = [0.0_f32];
        for _ in 0..RATE as usize {
            x = [0.1];
            gain.process(&mut x);
        }
        assert!((x[0] - 0.1 * db_to_gain(6.0)).abs() < 1e-3);
    }

    #[test]
    fn muestras_raras_no_rompen_la_dinamica() {
        let mut limiter = Limiter::new(RATE);
        let mut frame = [f32::NAN, f32::INFINITY];
        limiter.process(&mut frame);
        assert!(frame.iter().all(|s| s.is_finite()));
        let mut gate = Gate::new(RATE, -50.0);
        assert!(gate.gain(peak(&[f32::NAN]), true).is_finite());
        let mut comp = Compressor::new(RATE, 0.5);
        assert!(comp.gain(&[f32::NAN, f32::INFINITY]).is_finite());
        let mut deesser = DeEsser::new(RATE, 2, 0.5).unwrap();
        let mut frame = [f32::NAN, 0.5];
        deesser.process(&mut frame);
        assert!(frame.iter().all(|s| s.is_finite()));
        let mut gain = Gain::new(RATE);
        gain.set(true, 0.0, -18.0);
        let mut frame = [f32::INFINITY];
        gain.process(&mut frame);
        assert!(gain.current_db().is_finite());
    }
}
