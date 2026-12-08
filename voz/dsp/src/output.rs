//! "Mejorar sonido": el procesamiento de una salida (auriculares,
//! altavoces), sobre todo lo que suena por ella ya mezclado.
//!
//! Cadena: ecualizador → "Nivelar volumen" → "Subir volumen" → limitador.
//! El limitador va al final: con "Protección de oídos" su tope es el que
//! elige el usuario; sin ella, justo bajo el máximo y solo si algún bloque
//! puede subir el nivel, para que subir el volumen o los graves nunca
//! distorsione. Con todo apagado el audio sale exactamente como entró.
//!
//! Cada bloque se enciende y se apaga mezclándose suavemente (unos 20 ms),
//! igual que en Mejorar voz. Tiempo real: [`Output::process`] y
//! [`Output::apply`] no reservan memoria.
//!
//! Medidores (solo mientras Mixer tiene el panel abierto): nivel de entrada
//! y salida, cuánto baja Nivelar volumen, cuánto actúa el limitador y el
//! espectro de lo que suena, antes del ecualizador.

use crate::dynamics::{Compressor, Limiter, db_to_gain};
use crate::eq::Eq;
use crate::meter::{Meters, Probe, Stat};
use crate::mix::{MAX_CHANNELS, Mix, blend, fade_coef};
use crate::sound::SoundSettings;

/// Tope del limitador sin "Protección de oídos", en dB.
const SAFETY_CEILING_DB: f32 = -0.3;

pub struct Output {
    channels: usize,
    fade: f32,
    wet: Mix,
    eq_mix: Mix,
    level_mix: Mix,
    /// Ganancia de "Subir volumen" (se mueve suave hacia `boost_target`).
    boost: f32,
    boost_target: f32,
    /// "Protección de oídos" encendida (el limitador actúa siempre).
    protect: bool,
    eq: Eq,
    compressor: Compressor,
    limiter: Limiter,
    /// Estaba apagado del todo: al volver se limpia el estado de la cadena.
    resting: bool,
    probe: Probe,
}

fn on(flag: bool) -> f32 {
    if flag { 1.0 } else { 0.0 }
}

impl Output {
    /// `None` si el formato no tiene sentido (frecuencia o canales).
    pub fn new(rate: f32, channels: usize, settings: &SoundSettings) -> Option<Self> {
        if !(1..=MAX_CHANNELS).contains(&channels) || !rate.is_finite() || rate < 8_000.0 {
            return None;
        }
        let s = settings.clamped();
        let mut output = Self {
            channels,
            fade: fade_coef(rate),
            wet: Mix::new(on(s.enabled)),
            eq_mix: Mix::new(on(s.eq)),
            level_mix: Mix::new(on(s.level)),
            boost: 1.0,
            boost_target: 1.0,
            protect: false,
            eq: Eq::new(rate, channels, &s.bands),
            compressor: Compressor::new(rate, 0.0),
            limiter: Limiter::new(rate),
            resting: false,
            probe: Probe::new(rate),
        };
        output.apply(&s);
        output.boost = output.boost_target;
        Some(output)
    }

    /// Ajustes nuevos: cada bloque va hacia ellos sin clics.
    pub fn apply(&mut self, settings: &SoundSettings) {
        let s = settings.clamped();
        self.wet.target = on(s.enabled);
        self.eq_mix.target = on(s.eq);
        self.level_mix.target = on(s.level);
        self.eq.set(&s.bands);
        self.compressor.set_amount(s.level_amount as f32 / 100.0);
        self.boost_target = if s.boost {
            s.boost_pct as f32 / 100.0
        } else {
            1.0
        };
        self.protect = s.protect;
        let ceiling = if s.protect {
            -(s.protect_db as f32)
        } else {
            SAFETY_CEILING_DB
        };
        self.limiter.set_ceiling(db_to_gain(ceiling));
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

    pub fn reset(&mut self) {
        self.eq.reset();
        self.compressor.reset();
        self.limiter.reset();
    }

    /// Procesa audio intercalado en el sitio. Si no termina en un cuadro
    /// completo, lo que sobra se deja igual.
    pub fn process(&mut self, samples: &mut [f32]) {
        let ch = self.channels;
        let mut dry = [0.0f32; MAX_CHANNELS];
        let dry = &mut dry[..ch];
        self.eq.tick();
        let fade = self.fade;
        for frame in samples.chunks_exact_mut(ch) {
            for s in frame.iter_mut() {
                if !s.is_finite() {
                    *s = 0.0;
                }
            }
            self.probe.add(Stat::Input, frame);
            if self.wet.idle() {
                // Apagado del todo: el audio pasa tal cual, sin gastar CPU.
                self.resting = true;
                self.probe.spectrum(frame);
                self.probe.add(Stat::Output, frame);
                self.probe.frame_done();
                continue;
            }
            if self.resting {
                self.resting = false;
                self.reset();
            }
            let wet = self.wet.step(fade);
            dry.copy_from_slice(frame);

            self.probe.spectrum(frame);
            let eq = &mut self.eq;
            blend(&mut self.eq_mix, fade, frame, |f| eq.process_frame(f));
            self.probe.add(Stat::LevelIn, frame);
            let comp = &mut self.compressor;
            blend(&mut self.level_mix, fade, frame, |f| {
                let g = comp.gain(f);
                f.iter_mut().for_each(|s| *s *= g);
            });
            self.probe.add(Stat::LevelOut, frame);
            self.boost += (self.boost_target - self.boost) * fade;
            let boost = self.boost;
            if boost != 1.0 {
                frame.iter_mut().for_each(|s| *s *= boost);
            }
            self.probe.add(Stat::LimiterIn, frame);
            // Sin protección, solo hace falta si algo puede subir el nivel
            // (o aún se está apagando).
            let raising = !self.eq_mix.idle()
                || !self.level_mix.idle()
                || self.boost_target != 1.0
                || (self.boost - 1.0).abs() > 1e-4;
            if self.protect || raising {
                self.limiter.process(frame);
            } else {
                self.limiter.reset();
            }
            self.probe.add(Stat::LimiterOut, frame);

            if wet < 1.0 {
                for (y, x) in frame.iter_mut().zip(dry.iter()) {
                    *y = *x + (*y - *x) * wet;
                }
            }
            self.probe.add(Stat::Output, frame);
            self.probe.frame_done();
        }
        // "Subir volumen" en dB, para el panel.
        self.probe
            .set_gain(20.0 * self.boost.max(1e-6).log10());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dynamics::gain_to_db;

    const RATE: f32 = 48_000.0;

    fn tone(hz: f32, amp: f32, frames: usize, channels: usize) -> Vec<f32> {
        (0..frames * channels)
            .map(|i| {
                let n = (i / channels) as f32;
                amp * (2.0 * std::f32::consts::PI * hz * n / RATE).sin()
            })
            .collect()
    }

    fn peak(buf: &[f32]) -> f32 {
        buf.iter().fold(0.0f32, |m, x| m.max(x.abs()))
    }

    /// Procesa en bloques de 10 ms, como Windows.
    fn run(out: &mut Output, buf: &mut [f32], channels: usize) {
        for block in buf.chunks_mut(480 * channels) {
            out.process(block);
        }
    }

    #[test]
    fn recien_instalado_no_cambia_nada() {
        let mut out = Output::new(RATE, 2, &SoundSettings::default()).unwrap();
        let input = tone(440.0, 0.5, 9600, 2);
        let mut buf = input.clone();
        run(&mut out, &mut buf, 2);
        let diff = buf.iter().zip(&input).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
        assert!(diff < 1e-4, "{diff}");
    }

    #[test]
    fn subir_volumen_sube_sin_pasar_del_maximo() {
        let s = SoundSettings {
            boost: true,
            boost_pct: 200,
            ..SoundSettings::default()
        };
        let mut out = Output::new(RATE, 2, &s).unwrap();
        // Bajito: sale al doble.
        let mut quiet = tone(440.0, 0.1, 9600, 2);
        run(&mut out, &mut quiet, 2);
        let got = peak(&quiet[9600..]);
        assert!((got - 0.2).abs() < 0.01, "{got}");
        // Fuerte: el doble pasaría del máximo; el limitador lo frena.
        let mut loud = tone(440.0, 0.9, 9600, 2);
        run(&mut out, &mut loud, 2);
        assert!(peak(&loud) <= db_to_gain(SAFETY_CEILING_DB) + 1e-4);
    }

    #[test]
    fn con_todo_apagado_sale_igual_aunque_llegue_al_maximo() {
        let mut out = Output::new(RATE, 2, &SoundSettings::default()).unwrap();
        let input = tone(440.0, 1.0, 9600, 2);
        let mut buf = input.clone();
        run(&mut out, &mut buf, 2);
        assert_eq!(buf, input);
    }

    #[test]
    fn la_proteccion_pone_el_tope() {
        let s = SoundSettings {
            protect: true,
            protect_db: 12,
            ..SoundSettings::default()
        };
        let mut out = Output::new(RATE, 2, &s).unwrap();
        let mut buf = tone(440.0, 1.0, 9600, 2);
        run(&mut out, &mut buf, 2);
        assert!(gain_to_db(peak(&buf)) <= -12.0 + 0.01);
    }

    #[test]
    fn apagado_el_audio_pasa_tal_cual() {
        let s = SoundSettings {
            enabled: false,
            boost: true,
            boost_pct: 300,
            ..SoundSettings::default()
        };
        let mut out = Output::new(RATE, 6, &s).unwrap();
        let input = tone(440.0, 0.5, 4800, 6);
        let mut buf = input.clone();
        run(&mut out, &mut buf, 6);
        assert_eq!(buf, input);
    }

    #[test]
    fn mide_solo_si_se_pide() {
        let s = SoundSettings {
            boost: true,
            boost_pct: 200,
            ..SoundSettings::default()
        };
        let mut out = Output::new(RATE, 2, &s).unwrap();
        let mut buf = tone(440.0, 0.1, 9600, 2);
        run(&mut out, &mut buf, 2);
        assert!(out.meters().is_none(), "apagado no mide");
        out.set_metering(true);
        let mut buf = tone(440.0, 0.1, 9600, 2);
        run(&mut out, &mut buf, 2);
        let m = out.meters().expect("medidas");
        assert!((m.gain_db - 6.02).abs() < 0.1, "{}", m.gain_db);
        assert!(m.output_db > m.input_db + 5.0, "sube: {} > {}", m.output_db, m.input_db);
    }

    #[test]
    fn rechaza_formatos_sin_sentido() {
        let s = SoundSettings::default();
        assert!(Output::new(RATE, 0, &s).is_none());
        assert!(Output::new(RATE, 33, &s).is_none());
        assert!(Output::new(0.0, 2, &s).is_none());
        assert!(Output::new(f32::NAN, 2, &s).is_none());
    }
}
