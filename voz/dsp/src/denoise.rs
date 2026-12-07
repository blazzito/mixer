//! Supresión de ruido con RNNoise (Xiph), en su versión Rust `nnnoiseless`
//! (BSD-3): una red neuronal pequeña que separa la voz del ruido de fondo.
//!
//! RNNoise trabaja con bloques fijos de 10 ms a 48 kHz, así que el audio
//! entra y sale por un búfer de un bloque. El retraso total es constante
//! ([`LATENCY`]): el del búfer más el de RNNoise, que devuelve el bloque
//! anterior al que recibe (solapa ventanas de 20 ms).
//!
//! Tiempo real: no se reserva memoria después de [`Denoise::new`], salvo la
//! primera vez que se procesa en cada hilo (la FFT de RNNoise prepara su
//! plan, una sola vez).

use nnnoiseless::DenoiseState;

/// Muestras de un bloque de RNNoise (10 ms a 48 kHz).
pub const FRAME: usize = DenoiseState::FRAME_SIZE;
/// Única frecuencia con la que funciona.
pub const RATE: f32 = 48_000.0;
/// Retraso, en cuadros, entre lo que entra y lo que sale.
pub const LATENCY: usize = 2 * FRAME;
/// Más canales cuestan demasiado (una red por canal) y un micrófono no los
/// necesita.
pub const MAX_CHANNELS: usize = 2;

/// RNNoise espera muestras en la escala de 16 bits.
const SCALE: f32 = 32_768.0;

pub struct Denoise {
    states: Vec<Box<DenoiseState<'static>>>,
    input: Vec<[f32; FRAME]>,
    output: Vec<[f32; FRAME]>,
    pos: usize,
}

impl Denoise {
    /// `None` si no se puede con este formato (solo 48 kHz, 1 o 2 canales).
    pub fn new(rate: f32, channels: usize) -> Option<Self> {
        if rate != RATE || !(1..=MAX_CHANNELS).contains(&channels) {
            return None;
        }
        Some(Self {
            states: (0..channels).map(|_| DenoiseState::new()).collect(),
            input: vec![[0.0; FRAME]; channels],
            output: vec![[0.0; FRAME]; channels],
            pos: 0,
        })
    }

    /// Vacía los búferes (el flujo empezó de nuevo). La red conserva lo
    /// aprendido del ruido, que se adapta solo en unos bloques.
    pub fn reset(&mut self) {
        self.input.fill([0.0; FRAME]);
        self.output.fill([0.0; FRAME]);
        self.pos = 0;
    }

    /// Un cuadro (una muestra por canal) en el sitio: entra el de ahora y
    /// sale el de hace [`LATENCY`] cuadros, ya limpio.
    pub fn process(&mut self, frame: &mut [f32]) {
        let pos = self.pos;
        for ((sample, input), output) in frame
            .iter_mut()
            .zip(self.input.iter_mut())
            .zip(self.output.iter())
        {
            let x = if sample.is_finite() { *sample } else { 0.0 };
            input[pos] = (x * SCALE).clamp(-SCALE, SCALE);
            *sample = output[pos] / SCALE;
        }
        self.pos += 1;
        if self.pos == FRAME {
            self.pos = 0;
            for ((state, input), output) in self
                .states
                .iter_mut()
                .zip(self.input.iter())
                .zip(self.output.iter_mut())
            {
                state.process_frame(output, input);
                for s in output.iter_mut() {
                    if !s.is_finite() {
                        *s = 0.0;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ruido blanco determinista (generador lineal congruente).
    fn noise(len: usize, amplitude: f32) -> Vec<f32> {
        let mut seed = 0x1234_5678_u32;
        (0..len)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed as f32 / u32::MAX as f32 * 2.0 - 1.0) * amplitude
            })
            .collect()
    }

    fn energy(samples: &[f32]) -> f32 {
        samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32
    }

    #[test]
    fn solo_48_khz_y_hasta_dos_canales() {
        assert!(Denoise::new(48_000.0, 1).is_some());
        assert!(Denoise::new(48_000.0, 2).is_some());
        assert!(Denoise::new(44_100.0, 1).is_none());
        assert!(Denoise::new(48_000.0, 0).is_none());
        assert!(Denoise::new(48_000.0, 3).is_none());
    }

    #[test]
    fn baja_el_ruido_de_fondo() {
        let mut denoise = Denoise::new(RATE, 1).unwrap();
        let input = noise(RATE as usize * 2, 0.05);
        let mut out = input.clone();
        for sample in out.as_chunks_mut::<1>().0 {
            denoise.process(sample);
        }
        // El último segundo, ya adaptado: mucho menos ruido.
        let half = input.len() / 2;
        let before = energy(&input[half..]);
        let after = energy(&out[half..]);
        assert!(after < before / 10.0, "antes {before}, después {after}");
    }

    #[test]
    fn el_retraso_es_el_anunciado() {
        // Ráfagas de ruido: la salida sigue su envolvente con el retraso
        // real. Se busca el desfase con más correlación.
        let raw = noise(RATE as usize * 3, 0.6);
        let input: Vec<f32> = raw
            .iter()
            .enumerate()
            .map(|(n, x)| if (n / 2_000) % 3 == 0 { *x } else { 0.0 })
            .collect();
        let mut denoise = Denoise::new(RATE, 1).unwrap();
        let out: Vec<f32> = input
            .iter()
            .map(|x| {
                let mut frame = [*x];
                denoise.process(&mut frame);
                frame[0]
            })
            .collect();
        let correlation = |lag: usize| -> f64 {
            (0..input.len() - lag)
                .map(|n| f64::from(input[n] * out[n + lag]))
                .sum()
        };
        let best = (0..LATENCY + FRAME)
            .max_by(|a, b| correlation(*a).total_cmp(&correlation(*b)))
            .unwrap();
        assert_eq!(best, LATENCY);
    }

    #[test]
    fn muestras_raras_no_rompen_nada() {
        let mut denoise = Denoise::new(RATE, 2).unwrap();
        for n in 0..FRAME * 4 {
            let mut frame = if n % 7 == 0 {
                [f32::NAN, f32::INFINITY]
            } else {
                [0.3, -0.3]
            };
            denoise.process(&mut frame);
            assert!(frame.iter().all(|s| s.is_finite() && s.abs() <= 1.0 + 1e-3));
        }
    }
}
