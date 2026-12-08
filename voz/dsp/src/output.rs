//! "Mejorar sonido": el procesamiento de una salida (auriculares,
//! altavoces), sobre todo lo que suena por ella ya mezclado.
//!
//! Cadena: ecualizador → "Nivelar volumen" → "Subir volumen" → limitador.
//! El limitador va siempre al final: con "Protección de oídos" su tope es el
//! que elige el usuario; sin ella, justo bajo el máximo, para que subir el
//! volumen o los graves nunca distorsione.
//!
//! Cada bloque se enciende y se apaga mezclándose suavemente (unos 20 ms),
//! igual que en Mejorar voz. Tiempo real: [`Output::process`] y
//! [`Output::apply`] no reservan memoria.

use crate::dynamics::{Compressor, Limiter, db_to_gain};
use crate::eq::Eq;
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
    eq: Eq,
    compressor: Compressor,
    limiter: Limiter,
    /// Estaba apagado del todo: al volver se limpia el estado de la cadena.
    resting: bool,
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
            eq: Eq::new(rate, channels, &s.bands),
            compressor: Compressor::new(rate, 0.0),
            limiter: Limiter::new(rate),
            resting: false,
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
        let ceiling = if s.protect {
            -(s.protect_db as f32)
        } else {
            SAFETY_CEILING_DB
        };
        self.limiter.set_ceiling(db_to_gain(ceiling));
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
            if self.wet.idle() {
                // Apagado del todo: el audio pasa tal cual, sin gastar CPU.
                self.resting = true;
                continue;
            }
            if self.resting {
                self.resting = false;
                self.reset();
            }
            let wet = self.wet.step(fade);
            dry.copy_from_slice(frame);

            let eq = &mut self.eq;
            blend(&mut self.eq_mix, fade, frame, |f| eq.process_frame(f));
            let comp = &mut self.compressor;
            blend(&mut self.level_mix, fade, frame, |f| {
                let g = comp.gain(f);
                f.iter_mut().for_each(|s| *s *= g);
            });
            self.boost += (self.boost_target - self.boost) * fade;
            let boost = self.boost;
            if boost != 1.0 {
                frame.iter_mut().for_each(|s| *s *= boost);
            }
            self.limiter.process(frame);

            if wet < 1.0 {
                for (y, x) in frame.iter_mut().zip(dry.iter()) {
                    *y = *x + (*y - *x) * wet;
                }
            }
        }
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
    fn rechaza_formatos_sin_sentido() {
        let s = SoundSettings::default();
        assert!(Output::new(RATE, 0, &s).is_none());
        assert!(Output::new(RATE, 33, &s).is_none());
        assert!(Output::new(0.0, 2, &s).is_none());
        assert!(Output::new(f32::NAN, 2, &s).is_none());
    }
}
