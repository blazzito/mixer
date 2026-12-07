//! La cadena de "Mejorar voz": graves → ruido → [puerta, ecualizador,
//! de-esser y "Nivelar voz", en el orden elegido] → ganancia → limitador.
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
use crate::dynamics::{Compressor, DeEsser, Gain, Gate, Limiter, peak};
use crate::eq::Eq;
use crate::meter::{Meters, Probe, Stat};
use crate::settings::{Block, Settings};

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
    eq: Eq,
    deesser: Option<DeEsser>,
    compressor: Compressor,
    gain: Gain,
    limiter: Limiter,
    /// Original, para el interruptor general.
    dry: Delay,
    /// Antes de la supresión de ruido, para su mezcla.
    clean_dry: Delay,
    wet: Mix,
    hp_mix: Mix,
    noise_mix: Mix,
    eq_mix: Mix,
    deess_mix: Mix,
    level_mix: Mix,
    /// La cadena estuvo apagada del todo: al volver se limpia su memoria.
    resting: bool,
    /// Medidores para el panel de Mixer (apagados si nadie mira).
    probe: Probe,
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
            eq: Eq::new(rate, channels, &settings.bands),
            deesser: DeEsser::new(rate, channels, 0.0),
            compressor: Compressor::new(rate, 0.0),
            gain: Gain::new(rate),
            limiter: Limiter::new(rate),
            dry: Delay::new(delay, channels),
            clean_dry: Delay::new(delay, channels),
            wet: Mix::new(0.0),
            hp_mix: Mix::new(0.0),
            noise_mix: Mix::new(0.0),
            eq_mix: Mix::new(0.0),
            deess_mix: Mix::new(0.0),
            level_mix: Mix::new(0.0),
            resting: false,
            probe: Probe::new(rate),
        };
        voice.configure();
        for mix in voice.mixes() {
            mix.value = mix.target;
        }
        Some(voice)
    }

    fn mixes(&mut self) -> [&mut Mix; 6] {
        [
            &mut self.wet,
            &mut self.hp_mix,
            &mut self.noise_mix,
            &mut self.eq_mix,
            &mut self.deess_mix,
            &mut self.level_mix,
        ]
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

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Enciende o apaga los medidores (sin reservar memoria).
    pub fn set_metering(&mut self, on: bool) {
        self.probe.set_on(on);
    }

    pub fn is_metering(&self) -> bool {
        self.probe.is_on()
    }

    /// Medidas nuevas, unas 30 veces por segundo mientras están encendidos.
    pub fn meters(&mut self) -> Option<Meters> {
        self.probe.take()
    }

    /// Ajustes nuevos, en vivo y sin reservar memoria.
    pub fn apply(&mut self, settings: &Settings) {
        let settings = settings.clamped();
        if settings == self.settings {
            return;
        }
        self.settings = settings;
        self.configure();
    }

    /// Pasa los ajustes a cada bloque (sin reservar memoria).
    fn configure(&mut self) {
        let s = self.settings;
        self.high_pass.set_cutoff(self.rate, s.cutoff_hz as f32);
        self.gate.set_threshold(-(s.gate_db as f32));
        self.gate
            .set_times(s.gate_open_ms as f32, s.gate_close_ms as f32);
        self.eq.set(&s.bands);
        if let Some(d) = self.deesser.as_mut() {
            d.set_amount(s.deess_amount as f32 / 100.0);
        }
        self.compressor.set_amount(s.level_amount as f32 / 100.0);
        // Ganancia apagada = manual a 0 dB (llega suave).
        let manual = if s.gain { s.gain_db as f32 / 10.0 } else { 0.0 };
        self.gain
            .set(s.gain && s.gain_auto, manual, -(s.gain_target as f32));
        let on = |b: bool| if b { 1.0 } else { 0.0 };
        self.wet.target = on(s.enabled);
        self.hp_mix.target = on(s.high_pass);
        self.noise_mix.target = s.noise as f32 / 100.0;
        self.eq_mix.target = on(s.eq);
        self.deess_mix.target = on(s.deess && self.deesser.is_some());
        self.level_mix.target = on(s.level);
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
        self.eq.reset();
        if let Some(d) = self.deesser.as_mut() {
            d.reset();
        }
        self.compressor.reset();
        self.gain.reset();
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
        self.eq.tick();
        let order = self.settings.order;
        for frame in samples.chunks_exact_mut(ch) {
            for (x, s) in input.iter_mut().zip(frame.iter()) {
                *x = if s.is_finite() { *s } else { 0.0 };
            }
            self.probe.add(Stat::Input, input);
            self.dry.push(input, dry);
            if self.wet.idle() {
                // Apagado del todo: solo el retraso, sin gastar CPU.
                frame.copy_from_slice(dry);
                self.resting = true;
                self.probe.add(Stat::Output, frame);
                self.probe.frame_done();
                continue;
            }
            if self.resting {
                self.resting = false;
                self.reset_chain();
            }
            let wet = self.wet.step(self.fade);

            // Graves.
            frame.copy_from_slice(input);
            let fade = self.fade;
            let hp = &mut self.high_pass;
            blend(&mut self.hp_mix, fade, frame, |f| hp.process_frame(f));

            // Ruido: mezcla de lo limpio con lo de antes, alineados.
            self.clean_dry.push(frame, clean);
            self.probe.add(Stat::NoiseIn, clean);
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
            self.probe.add(Stat::NoiseOut, frame);

            // Los cuatro que se pueden reordenar.
            for block in order {
                match block {
                    Block::Gate => {
                        self.probe.add(Stat::GateIn, frame);
                        let gain = self.gate.gain(peak(frame), self.settings.gate);
                        frame.iter_mut().for_each(|y| *y *= gain);
                        self.probe.add(Stat::GateOut, frame);
                    }
                    Block::Eq => {
                        self.probe.spectrum(frame);
                        let eq = &mut self.eq;
                        blend(&mut self.eq_mix, fade, frame, |f| eq.process_frame(f));
                    }
                    Block::DeEsser => {
                        if let Some(d) = self.deesser.as_mut() {
                            self.probe.add(Stat::DeessIn, frame);
                            blend(&mut self.deess_mix, fade, frame, |f| d.process(f));
                            self.probe.add(Stat::DeessOut, frame);
                        }
                    }
                    Block::Level => {
                        self.probe.add(Stat::LevelIn, frame);
                        let comp = &mut self.compressor;
                        blend(&mut self.level_mix, fade, frame, |f| {
                            let g = comp.gain(f);
                            f.iter_mut().for_each(|y| *y *= g);
                        });
                        self.probe.add(Stat::LevelOut, frame);
                    }
                }
            }

            // Ganancia final y limitador (siempre al final).
            self.gain.process(frame);
            self.probe.add(Stat::LimiterIn, frame);
            self.limiter.process(frame);
            self.probe.add(Stat::LimiterOut, frame);

            // Interruptor general.
            for (y, d) in frame.iter_mut().zip(dry.iter()) {
                *y = *d + (*y - *d) * wet;
            }
            self.probe.add(Stat::Output, frame);
            self.probe.frame_done();
        }
        self.probe.set_gain(self.gain.current_db());
    }
}

/// Pasa `frame` por `process` mezclado con lo que entró según `mix`: así un
/// bloque se enciende y se apaga sin clics. Quieto en cero, se salta.
fn blend(mix: &mut Mix, fade: f32, frame: &mut [f32], process: impl FnOnce(&mut [f32])) {
    if mix.idle() {
        return;
    }
    let amount = mix.step(fade);
    let mut before = [0.0f32; MAX_CHANNELS];
    let before = &mut before[..frame.len()];
    before.copy_from_slice(frame);
    process(frame);
    if amount < 1.0 {
        for (y, x) in frame.iter_mut().zip(before.iter()) {
            *y = *x + (*y - *x) * amount;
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
            let mut s = Settings {
                enabled: n % 20 < 10,
                high_pass: n % 6 < 3,
                cutoff_hz: if n % 8 < 4 { 80 } else { 400 },
                noise: if n % 10 < 5 { 0 } else { 100 },
                gate: n % 4 < 2,
                eq: n % 7 < 4,
                deess: n % 5 < 2,
                level: n % 9 < 5,
                gain: n % 11 < 6,
                gain_db: if n % 3 == 0 { 60 } else { -60 },
                ..Settings::default()
            };
            s.bands[4].db = if n % 12 < 6 { 120 } else { -120 };
            voice.apply(&s);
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
    fn con_todo_neutro_es_transparente() {
        let settings = Settings {
            high_pass: false,
            noise: 0,
            ..Settings::default()
        };
        let mut voice = Voice::new(RATE, 2, settings).unwrap();
        let input: Vec<f32> = sine(440.0, 0.2, 0.5)
            .into_iter()
            .flat_map(|s| [s, -s])
            .collect();
        let mut out = input.clone();
        voice.process(&mut out);
        let lat = voice.latency() * 2;
        let worst = out[lat..]
            .iter()
            .zip(input.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(worst < 1e-5, "{worst}");
    }

    #[test]
    fn el_orden_cambia_el_resultado() {
        // Ecualizador +12 dB y luego la puerta, o al revés: una señal a
        // -60 dB pasa la puerta (umbral -50) solo si el ecualizador va antes.
        let mut settings = Settings {
            high_pass: false,
            noise: 0,
            gate: true,
            gate_db: 50,
            eq: true,
            ..Settings::default()
        };
        settings.bands[2].db = 120; // +12 dB a 400 Hz
        let run = |order| {
            let mut voice = Voice::new(RATE, 1, Settings { order, ..settings }).unwrap();
            let mut out = sine(400.0, 1.0, db_to_gain(-60.0));
            voice.process(&mut out);
            let tail = &out[out.len() / 2..];
            tail.iter().fold(0.0_f32, |p, s| p.max(s.abs()))
        };
        let eq_first = run([Block::Eq, Block::Gate, Block::DeEsser, Block::Level]);
        let gate_first = run(Block::DEFAULT_ORDER);
        assert!(eq_first > gate_first * 10.0, "{eq_first} vs {gate_first}");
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
