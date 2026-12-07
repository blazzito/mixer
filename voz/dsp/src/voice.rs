//! La cadena de "Mejorar voz": graves → ruido → puerta → limitador.
//!
//! Los ajustes cambian en vivo sin clics: cada bloque se mezcla con lo que
//! entra en él mediante una proporción que se mueve suavemente (unos 20 ms)
//! hacia su objetivo. Lo mismo el interruptor general, que mezcla la salida
//! con el audio original.
//!
//! El retraso es siempre el mismo ([`Voice::latency`]), con la supresión de
//! ruido encendida o no: el audio sin limpiar pasa por una línea de retraso
//! igual, así las mezclas quedan alineadas y Windows conoce el retraso real.
//!
//! Tiempo real: [`Voice::process`] y [`Voice::apply`] no reservan memoria.

use crate::HighPass;
use crate::denoise::{self, Denoise};
use crate::dynamics::{Gate, Limiter, peak};
use crate::settings::Settings;

/// Tiempo de las mezclas al cambiar un ajuste.
const FADE_S: f32 = 0.02;

/// Retraso fijo de `len` cuadros, para audio intercalado.
struct Delay {
    buf: Vec<f32>,
    channels: usize,
    pos: usize,
}

impl Delay {
    fn new(len: usize, channels: usize) -> Self {
        Self {
            buf: vec![0.0; len * channels],
            channels,
            pos: 0,
        }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
    }

    /// Mete un cuadro y deja en `out` el de hace `len` cuadros.
    fn push(&mut self, frame: &[f32], out: &mut [f32]) {
        if self.buf.is_empty() {
            out.copy_from_slice(frame);
            return;
        }
        let slot = &mut self.buf[self.pos..self.pos + self.channels];
        out.copy_from_slice(slot);
        slot.copy_from_slice(frame);
        self.pos += self.channels;
        if self.pos == self.buf.len() {
            self.pos = 0;
        }
    }
}

/// Proporción que se mueve hacia su objetivo con un polo.
#[derive(Debug, Clone, Copy)]
struct Mix {
    value: f32,
    target: f32,
}

impl Mix {
    fn new(target: f32) -> Self {
        Self {
            value: target,
            target,
        }
    }

    fn step(&mut self, coef: f32) -> f32 {
        self.value += (self.target - self.value) * coef;
        if (self.value - self.target).abs() < 1e-4 {
            self.value = self.target;
        }
        self.value
    }

    /// Quieta en cero: el bloque no hace nada y puede saltarse.
    fn idle(&self) -> bool {
        self.value == 0.0 && self.target == 0.0
    }
}

/// Máximo de canales que maneja la cadena (los cuadros se copian a la pila).
pub const MAX_CHANNELS: usize = 32;

pub struct Voice {
    channels: usize,
    rate: f32,
    settings: Settings,
    fade: f32,
    high_pass: HighPass,
    denoise: Option<Denoise>,
    gate: Gate,
    limiter: Limiter,
    /// Original, para el interruptor general.
    dry: Delay,
    /// Antes de la supresión de ruido, para su mezcla.
    clean_dry: Delay,
    wet: Mix,
    hp_mix: Mix,
    noise_mix: Mix,
    /// La cadena estuvo apagada del todo: al volver se limpia su memoria.
    resting: bool,
}

impl Voice {
    /// Prepara la cadena (reserva aquí, fuera del tiempo real). `None` si
    /// el formato no sirve. La supresión de ruido solo existe a 48 kHz y
    /// con 1 o 2 canales; si no, ese bloque no hace nada.
    pub fn new(rate: f32, channels: usize, settings: Settings) -> Option<Self> {
        if !(1..=MAX_CHANNELS).contains(&channels) {
            return None;
        }
        let settings = settings.clamped();
        let high_pass = HighPass::new(rate, channels, settings.cutoff_hz as f32)?;
        let denoise = Denoise::new(rate, channels);
        let delay = if denoise.is_some() {
            denoise::LATENCY
        } else {
            0
        };
        let mut voice = Self {
            channels,
            rate,
            settings,
            fade: 1.0 - (-1.0 / (FADE_S * rate)).exp(),
            high_pass,
            denoise,
            gate: Gate::new(rate, -(settings.gate_db as f32)),
            limiter: Limiter::new(rate),
            dry: Delay::new(delay, channels),
            clean_dry: Delay::new(delay, channels),
            wet: Mix::new(0.0),
            hp_mix: Mix::new(0.0),
            noise_mix: Mix::new(0.0),
            resting: false,
        };
        voice.set_targets();
        voice.wet.value = voice.wet.target;
        voice.hp_mix.value = voice.hp_mix.target;
        voice.noise_mix.value = voice.noise_mix.target;
        Some(voice)
    }

    /// Retraso en cuadros entre lo que entra y lo que sale.
    pub fn latency(&self) -> usize {
        if self.denoise.is_some() {
            denoise::LATENCY
        } else {
            0
        }
    }

    pub fn has_denoise(&self) -> bool {
        self.denoise.is_some()
    }

    pub fn settings(&self) -> Settings {
        self.settings
    }

    /// Ajustes nuevos, en vivo y sin reservar memoria.
    pub fn apply(&mut self, settings: Settings) {
        let settings = settings.clamped();
        if settings == self.settings {
            return;
        }
        if settings.cutoff_hz != self.settings.cutoff_hz {
            self.high_pass
                .set_cutoff(self.rate, settings.cutoff_hz as f32);
        }
        if settings.gate_db != self.settings.gate_db {
            self.gate.set_threshold(-(settings.gate_db as f32));
        }
        self.settings = settings;
        self.set_targets();
    }

    fn set_targets(&mut self) {
        let s = self.settings;
        self.wet.target = if s.enabled { 1.0 } else { 0.0 };
        self.hp_mix.target = if s.high_pass { 1.0 } else { 0.0 };
        self.noise_mix.target = s.noise as f32 / 100.0;
    }

    /// El flujo empezó de nuevo: se olvida el audio anterior.
    pub fn reset(&mut self) {
        self.reset_chain();
        self.dry.reset();
    }

    fn reset_chain(&mut self) {
        self.high_pass.reset();
        if let Some(d) = self.denoise.as_mut() {
            d.reset();
        }
        self.gate.reset();
        self.limiter.reset();
        self.clean_dry.reset();
    }

    /// Procesa audio intercalado en el sitio. Si no termina en un cuadro
    /// completo, lo que sobra se deja igual.
    pub fn process(&mut self, samples: &mut [f32]) {
        let ch = self.channels;
        let mut dry = [0.0f32; MAX_CHANNELS];
        let mut clean = [0.0f32; MAX_CHANNELS];
        let mut input = [0.0f32; MAX_CHANNELS];
        let (dry, clean, input) = (&mut dry[..ch], &mut clean[..ch], &mut input[..ch]);
        for frame in samples.chunks_exact_mut(ch) {
            for (x, s) in input.iter_mut().zip(frame.iter()) {
                *x = if s.is_finite() { *s } else { 0.0 };
            }
            self.dry.push(input, dry);
            if self.wet.idle() {
                // Apagado del todo: solo el retraso, sin gastar CPU.
                frame.copy_from_slice(dry);
                self.resting = true;
                continue;
            }
            if self.resting {
                self.resting = false;
                self.reset_chain();
            }
            let wet = self.wet.step(self.fade);

            // Graves.
            let hp = self.hp_mix.step(self.fade);
            frame.copy_from_slice(input);
            if hp > 0.0 {
                self.high_pass.process_frame(frame);
                for (y, x) in frame.iter_mut().zip(input.iter()) {
                    *y = *x + (*y - *x) * hp;
                }
            }

            // Ruido: mezcla de lo limpio con lo de antes, alineados.
            self.clean_dry.push(frame, clean);
            let noise = self.noise_mix.step(self.fade);
            match self.denoise.as_mut() {
                Some(d) if !self.noise_mix.idle() => {
                    d.process(frame);
                    for (y, c) in frame.iter_mut().zip(clean.iter()) {
                        *y = *c + (*y - *c) * noise;
                    }
                }
                _ => frame.copy_from_slice(clean),
            }

            // Puerta y limitador.
            let gain = self.gate.gain(peak(frame), self.settings.gate);
            for y in frame.iter_mut() {
                *y *= gain;
            }
            self.limiter.process(frame);

            // Interruptor general.
            for (y, d) in frame.iter_mut().zip(dry.iter()) {
                *y = *d + (*y - *d) * wet;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dynamics::db_to_gain;

    const RATE: f32 = 48_000.0;

    fn sine(freq: f32, seconds: f32, amplitude: f32) -> Vec<f32> {
        (0..(seconds * RATE) as usize)
            .map(|n| amplitude * (2.0 * std::f32::consts::PI * freq * n as f32 / RATE).sin())
            .collect()
    }

    fn off() -> Settings {
        Settings {
            enabled: false,
            ..Settings::default()
        }
    }

    #[test]
    fn apagado_el_audio_sale_igual_pero_retrasado() {
        let mut voice = Voice::new(RATE, 1, off()).unwrap();
        let input = sine(440.0, 0.1, 0.5);
        let mut out = input.clone();
        voice.process(&mut out);
        let lat = voice.latency();
        assert_eq!(lat, denoise::LATENCY);
        assert!(out[..lat].iter().all(|s| *s == 0.0));
        assert_eq!(&out[lat..], &input[..input.len() - lat]);
    }

    #[test]
    fn sin_supresion_posible_no_hay_retraso() {
        let voice = Voice::new(44_100.0, 1, Settings::default()).unwrap();
        assert!(!voice.has_denoise());
        assert_eq!(voice.latency(), 0);
        let voice = Voice::new(RATE, 4, Settings::default()).unwrap();
        assert!(!voice.has_denoise());
    }

    #[test]
    fn encendido_quita_graves_y_limita() {
        let settings = Settings {
            noise: 0,
            cutoff_hz: 200,
            ..Settings::default()
        };
        let mut voice = Voice::new(RATE, 2, settings).unwrap();
        // Graves fuertes (50 Hz) y picos por encima de 0 dB.
        let mut out: Vec<f32> = sine(50.0, 1.0, 2.0)
            .into_iter()
            .flat_map(|s| [s, s])
            .collect();
        voice.process(&mut out);
        let ceiling = db_to_gain(-1.0);
        assert!(out.iter().all(|s| s.abs() <= ceiling + 1e-6));
        let tail = &out[out.len() / 2..];
        let peak = tail.iter().fold(0.0_f32, |p, s| p.max(s.abs()));
        assert!(peak < 0.3, "los graves bajan: {peak}");
    }

    #[test]
    fn cambiar_ajustes_no_da_saltos() {
        let mut voice = Voice::new(RATE, 1, off()).unwrap();
        let mut out = sine(300.0, 1.0, 0.3);
        let blocks: Vec<&mut [f32]> = out.chunks_mut(480).collect();
        for (n, block) in blocks.into_iter().enumerate() {
            // Encender, apagar y cambiar todo mientras suena.
            let s = Settings {
                enabled: n % 20 < 10,
                high_pass: n % 6 < 3,
                cutoff_hz: if n % 8 < 4 { 80 } else { 400 },
                noise: if n % 10 < 5 { 0 } else { 100 },
                gate: n % 4 < 2,
                gate_db: 50,
            };
            voice.apply(s);
            voice.process(block);
        }
        // Sin saltos bruscos entre muestras: un seno de 300 Hz a 0,3 cambia
        // como mucho ~0,012 por muestra; se deja margen para las mezclas.
        let worst = out
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0_f32, f32::max);
        assert!(worst < 0.1, "salto de {worst}");
        assert!(out.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn la_puerta_baja_el_silencio_si_esta_encendida() {
        let settings = Settings {
            noise: 0,
            gate: true,
            gate_db: 40,
            ..Settings::default()
        };
        let mut voice = Voice::new(RATE, 1, settings).unwrap();
        let mut quiet = sine(1_000.0, 1.0, db_to_gain(-60.0));
        voice.process(&mut quiet);
        let tail = &quiet[quiet.len() / 2..];
        let peak = tail.iter().fold(0.0_f32, |p, s| p.max(s.abs()));
        assert!(peak < db_to_gain(-90.0), "{peak}");
    }

    #[test]
    fn muestras_raras_y_cuadros_incompletos() {
        let mut voice = Voice::new(RATE, 2, Settings::default()).unwrap();
        let mut samples = vec![f32::NAN, f32::INFINITY, 0.5, -0.5, 0.25];
        voice.process(&mut samples);
        assert!(samples[..4].iter().all(|s| s.is_finite()));
        assert_eq!(samples[4], 0.25);
        assert!(Voice::new(RATE, 0, Settings::default()).is_none());
        assert!(Voice::new(RATE, 33, Settings::default()).is_none());
    }
}
