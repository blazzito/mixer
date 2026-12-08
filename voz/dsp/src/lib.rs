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
pub mod eq;
pub mod filter;
pub mod ids;
pub mod meter;
pub mod mix;
#[cfg(feature = "cadena")]
pub mod output;
pub mod settings;
pub mod sound;
#[cfg(feature = "cadena")]
pub mod voice;

pub use meter::Meters;
#[cfg(feature = "cadena")]
pub use output::Output;
pub use settings::Settings;
pub use sound::SoundSettings;
#[cfg(feature = "cadena")]
pub use voice::Voice;

pub use filter::{Coeffs, Shape};

/// Filtro paso alto para audio intercalado (L R L R…), con su estado por canal.
#[derive(Debug, Clone)]
pub struct HighPass {
    coeffs: Coeffs,
    state: Vec<filter::State>,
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
            state: vec![filter::State::default(); channels],
        })
    }

    pub fn channels(&self) -> usize {
        self.state.len()
    }

    /// Olvida lo anterior (el flujo de audio empezó de nuevo).
    pub fn reset(&mut self) {
        self.state.iter_mut().for_each(filter::State::reset);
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
        for (sample, state) in frame.iter_mut().zip(self.state.iter_mut()) {
            *sample = state.tick(&self.coeffs, *sample);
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
