//! Procesamiento de la voz de Mixer.
//!
//! Todo aquí es Rust seguro y sin tocar Windows: la DLL del efecto (`apo`)
//! solo le pasa el audio a [`Voice`]. Reglas para lo que corre en tiempo
//! real: no reserva memoria, no bloquea y nunca entra en pánico; una muestra
//! rara (NaN, infinito) se trata como silencio.
//!
//! Única dependencia: `nnnoiseless` (BSD-3), la supresión de ruido, con la
//! feature `cadena` (Mixer usa este crate sin ella: solo nombres y ajustes).

#![forbid(unsafe_code)]

#[cfg(feature = "cadena")]
pub mod denoise;
pub mod dynamics;
pub mod ids;
pub mod settings;
#[cfg(feature = "cadena")]
pub mod voice;

pub use settings::Settings;
#[cfg(feature = "cadena")]
pub use voice::Voice;

/// Coeficientes de un filtro de segundo orden (biquad), ya normalizados.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coeffs {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Coeffs {
    /// Paso alto de Butterworth (Q = 0,707) según el "Audio EQ Cookbook"
    /// (R. Bristow-Johnson). `None` si los parámetros no tienen sentido.
    pub fn high_pass(rate: f32, cutoff: f32) -> Option<Self> {
        let valid = rate.is_finite()
            && cutoff.is_finite()
            && (8_000.0..=768_000.0).contains(&rate)
            && cutoff > 0.0
            && cutoff < rate * 0.45;
        if !valid {
            return None;
        }
        let w0 = 2.0 * std::f64::consts::PI * f64::from(cutoff) / f64::from(rate);
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        Some(Self {
            b0: ((1.0 + cos) / 2.0 / a0) as f32,
            b1: (-(1.0 + cos) / a0) as f32,
            b2: ((1.0 + cos) / 2.0 / a0) as f32,
            a1: (-2.0 * cos / a0) as f32,
            a2: ((1.0 - alpha) / a0) as f32,
        })
    }
}

/// Por debajo de esto el estado del filtro se pone a cero: evita números
/// "denormales", que en algunas CPU hacen el cálculo muchísimo más lento.
const DENORMAL: f32 = 1.0e-20;

/// Filtro paso alto para audio intercalado (L R L R…), con su estado por canal.
#[derive(Debug, Clone)]
pub struct HighPass {
    coeffs: Coeffs,
    /// Estado de cada canal (forma directa II transpuesta).
    state: Vec<[f32; 2]>,
}

impl HighPass {
    /// Reserva la memoria aquí, fuera del tiempo real. `None` si los
    /// parámetros no son válidos.
    pub fn new(rate: f32, channels: usize, cutoff: f32) -> Option<Self> {
        if !(1..=32).contains(&channels) {
            return None;
        }
        Some(Self {
            coeffs: Coeffs::high_pass(rate, cutoff)?,
            state: vec![[0.0; 2]; channels],
        })
    }

    pub fn channels(&self) -> usize {
        self.state.len()
    }

    /// Olvida lo anterior (el flujo de audio empezó de nuevo).
    pub fn reset(&mut self) {
        self.state.fill([0.0; 2]);
    }

    /// Cambia el corte sin reservar memoria. Si no es válido, se queda el de
    /// antes.
    pub fn set_cutoff(&mut self, rate: f32, cutoff: f32) {
        if let Some(coeffs) = Coeffs::high_pass(rate, cutoff) {
            self.coeffs = coeffs;
        }
    }

    /// Filtra en el sitio. Si el búfer no termina en un cuadro completo, lo
    /// que sobra se deja como está.
    pub fn process(&mut self, samples: &mut [f32]) {
        let channels = self.state.len();
        for frame in samples.chunks_exact_mut(channels) {
            self.process_frame(frame);
        }
    }

    /// Un cuadro (una muestra por canal) en el sitio.
    pub fn process_frame(&mut self, frame: &mut [f32]) {
        let Coeffs { b0, b1, b2, a1, a2 } = self.coeffs;
        for (sample, [z1, z2]) in frame.iter_mut().zip(self.state.iter_mut()) {
            let x = if sample.is_finite() { *sample } else { 0.0 };
            let y = b0 * x + *z1;
            *z1 = b1 * x - a1 * y + *z2;
            *z2 = b2 * x - a2 * y;
            if z1.abs() < DENORMAL {
                *z1 = 0.0;
            }
            if z2.abs() < DENORMAL {
                *z2 = 0.0;
            }
            *sample = y;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    /// Amplitud de salida de un seno de `freq` Hz, ya estable.
    fn gain_at(freq: f32, cutoff: f32) -> f32 {
        let mut filter = HighPass::new(RATE, 1, cutoff).unwrap();
        let mut signal: Vec<f32> = (0..RATE as usize)
            .map(|n| (2.0 * std::f32::consts::PI * freq * n as f32 / RATE).sin())
            .collect();
        filter.process(&mut signal);
        signal[RATE as usize / 2..]
            .iter()
            .fold(0.0_f32, |peak, s| peak.max(s.abs()))
    }

    #[test]
    fn deja_pasar_la_voz_y_quita_los_graves() {
        let voice = gain_at(1_000.0, 80.0);
        assert!((voice - 1.0).abs() < 0.01, "1 kHz casi intacto: {voice}");
        // A -3 dB en el corte.
        let at_cutoff = gain_at(80.0, 80.0);
        assert!((at_cutoff - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.02);
        // Segundo orden: 12 dB por octava; a 30 Hz queda poco.
        assert!(gain_at(30.0, 80.0) < 0.16);
    }

    #[test]
    fn quita_la_continua() {
        let mut filter = HighPass::new(RATE, 2, 80.0).unwrap();
        let mut dc = vec![0.5_f32; RATE as usize * 2];
        filter.process(&mut dc);
        assert!(dc[dc.len() - 2..].iter().all(|s| s.abs() < 1e-4));
    }

    #[test]
    fn cada_canal_tiene_su_estado() {
        let mut filter = HighPass::new(RATE, 2, 80.0).unwrap();
        // Izquierda con señal, derecha en silencio: la derecha sigue en 0.
        let mut samples: Vec<f32> = (0..2_000)
            .map(|n| if n % 2 == 0 { 0.8 } else { 0.0 })
            .collect();
        filter.process(&mut samples);
        assert!(samples.iter().skip(1).step_by(2).all(|s| *s == 0.0));
    }

    #[test]
    fn muestras_raras_no_rompen_nada() {
        let mut filter = HighPass::new(RATE, 1, 80.0).unwrap();
        let mut samples = vec![f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.3, 1e-38];
        filter.process(&mut samples);
        assert!(samples.iter().all(|s| s.is_finite()));
        // Y el estado sigue sano para lo que venga.
        let mut more = vec![0.1_f32; 64];
        filter.process(&mut more);
        assert!(more.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn un_cuadro_incompleto_se_deja_igual() {
        let mut filter = HighPass::new(RATE, 2, 80.0).unwrap();
        let mut samples = vec![0.5_f32; 5];
        filter.process(&mut samples);
        assert_eq!(samples[4], 0.5);
    }

    #[test]
    fn parametros_invalidos() {
        assert!(HighPass::new(RATE, 0, 80.0).is_none());
        assert!(HighPass::new(RATE, 33, 80.0).is_none());
        assert!(HighPass::new(0.0, 1, 80.0).is_none());
        assert!(HighPass::new(f32::NAN, 1, 80.0).is_none());
        assert!(HighPass::new(RATE, 1, 0.0).is_none());
        assert!(HighPass::new(RATE, 1, 30_000.0).is_none());
    }
}
