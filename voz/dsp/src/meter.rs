//! Medidores de "Mejorar voz" para el panel de Mixer: el nivel de lo que
//! entra y sale, cuánto quita cada bloque y un espectro grueso de la voz
//! (lo que le llega al ecualizador).
//!
//! Privacidad: solo salen niveles (unas 30 veces por segundo) y un espectro
//! de 64 bandas suavizado en unos 300 ms. Con eso no se puede reconstruir
//! lo que se dijo. Y el efecto solo los calcula mientras Mixer mira (con el
//! panel abierto).
//!
//! [`Meters`] viaja como palabras de 32 bits ([`Meters::to_words`],
//! [`Meters::from_words`]): así lo comparten el efecto y Mixer.

/// Bandas del espectro, de 20 Hz a 20 kHz en escala logarítmica.
pub const BANDS: usize = 64;
const FIELDS: usize = 9;
/// Palabras de 32 bits de unos [`Meters`].
pub const WORDS: usize = FIELDS + BANDS;
/// Nivel mínimo (silencio), en dBFS.
pub const FLOOR_DB: f32 = -100.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Meters {
    /// Lo que entra al efecto (dBFS, RMS).
    pub input_db: f32,
    /// Lo que sale hacia las apps.
    pub output_db: f32,
    /// Cuánto baja la supresión de ruido (dB, 0 o más).
    pub noise_removed_db: f32,
    /// Lo que le llega a la puerta (para "Detectar mi ruido").
    pub gate_in_db: f32,
    /// Cuánto baja cada bloque (dB, 0 o más).
    pub gate_db: f32,
    pub deess_db: f32,
    pub level_db: f32,
    /// Ganancia aplicada (dB, con signo).
    pub gain_db: f32,
    pub limiter_db: f32,
    /// dBFS por banda (ver [`band_hz`]).
    pub spectrum: [f32; BANDS],
}

impl Meters {
    pub const SILENT: Self = Self {
        input_db: FLOOR_DB,
        output_db: FLOOR_DB,
        noise_removed_db: 0.0,
        gate_in_db: FLOOR_DB,
        gate_db: 0.0,
        deess_db: 0.0,
        level_db: 0.0,
        gain_db: 0.0,
        limiter_db: 0.0,
        spectrum: [FLOOR_DB; BANDS],
    };

    pub fn to_words(&self) -> [u32; WORDS] {
        let mut words = [0u32; WORDS];
        let fields = [
            self.input_db,
            self.output_db,
            self.noise_removed_db,
            self.gate_in_db,
            self.gate_db,
            self.deess_db,
            self.level_db,
            self.gain_db,
            self.limiter_db,
        ];
        for (w, v) in words
            .iter_mut()
            .zip(fields.iter().chain(self.spectrum.iter()))
        {
            *w = v.to_bits();
        }
        words
    }

    /// Lo contrario de [`Meters::to_words`]. Todo lo que no sea un número
    /// razonable se acota: los datos vienen de otro proceso.
    pub fn from_words(words: &[u32]) -> Option<Self> {
        if words.len() != WORDS {
            return None;
        }
        let level = |i: usize| clean(f32::from_bits(words[i]), FLOOR_DB, 20.0, FLOOR_DB);
        let cut = |i: usize| clean(f32::from_bits(words[i]), 0.0, 120.0, 0.0);
        let mut spectrum = [FLOOR_DB; BANDS];
        for (b, w) in spectrum.iter_mut().zip(&words[FIELDS..]) {
            *b = clean(f32::from_bits(*w), FLOOR_DB, 20.0, FLOOR_DB);
        }
        Some(Self {
            input_db: level(0),
            output_db: level(1),
            noise_removed_db: cut(2),
            gate_in_db: level(3),
            gate_db: cut(4),
            deess_db: cut(5),
            level_db: cut(6),
            gain_db: clean(f32::from_bits(words[7]), -60.0, 60.0, 0.0),
            limiter_db: cut(8),
            spectrum,
        })
    }
}

/// Memoria compartida entre el efecto (escribe) y Mixer (lee): una página
/// con palabras de 32 bits. Cada lado la ve como `&[AtomicU32]`; aquí está
/// el protocolo, sin `unsafe`.
///
/// Diseño: `[MAGIC, secuencia, serie, medidas…]`. La secuencia es impar
/// mientras se escribe (un "seqlock"): quien lee reintenta si la ve impar o
/// si cambió entre el principio y el final. La serie sube con cada
/// publicación: si no se mueve, el micrófono no está procesando audio.
pub mod share {
    use std::sync::atomic::{AtomicU32, Ordering, fence};

    use super::{Meters, WORDS};

    pub const MAGIC: u32 = u32::from_le_bytes(*b"MXV1");
    const SEQ: usize = 1;
    const SERIAL: usize = 2;
    const DATA: usize = 3;
    /// Palabras que ocupa.
    pub const LEN: usize = DATA + WORDS;
    /// Bytes que ocupa.
    pub const BYTES: usize = LEN * 4;

    /// Publica unas medidas. Un solo escritor a la vez.
    pub fn write(slots: &[AtomicU32], meters: &Meters) {
        if slots.len() < LEN {
            return;
        }
        let seq = slots[SEQ].load(Ordering::Relaxed);
        let seq = seq | 1; // por si quedó a medias
        slots[SEQ].store(seq, Ordering::Relaxed);
        fence(Ordering::Release);
        slots[0].store(MAGIC, Ordering::Relaxed);
        for (slot, w) in slots[DATA..LEN].iter().zip(meters.to_words()) {
            slot.store(w, Ordering::Relaxed);
        }
        let serial = slots[SERIAL].load(Ordering::Relaxed).wrapping_add(1);
        slots[SERIAL].store(serial, Ordering::Relaxed);
        slots[SEQ].store(seq.wrapping_add(1), Ordering::Release);
    }

    /// Lee las últimas medidas y su número de serie. `None` si no hay o
    /// si no se pudo leer entero (se escribía justo entonces).
    pub fn read(slots: &[AtomicU32]) -> Option<(u32, Meters)> {
        if slots.len() < LEN {
            return None;
        }
        for _ in 0..4 {
            let before = slots[SEQ].load(Ordering::Acquire);
            if before & 1 == 1 {
                std::hint::spin_loop();
                continue;
            }
            let magic = slots[0].load(Ordering::Relaxed);
            let serial = slots[SERIAL].load(Ordering::Relaxed);
            let mut words = [0u32; WORDS];
            for (w, slot) in words.iter_mut().zip(&slots[DATA..LEN]) {
                *w = slot.load(Ordering::Relaxed);
            }
            fence(Ordering::Acquire);
            if slots[SEQ].load(Ordering::Relaxed) != before {
                continue;
            }
            if magic != MAGIC {
                return None;
            }
            return Meters::from_words(&words).map(|m| (serial, m));
        }
        None
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn lo_escrito_se_lee() {
            let slots: Vec<AtomicU32> = (0..LEN).map(|_| AtomicU32::new(0)).collect();
            assert!(read(&slots).is_none(), "vacía");
            let mut m = Meters::SILENT;
            m.output_db = -30.0;
            write(&slots, &m);
            let (one, got) = read(&slots).unwrap();
            assert_eq!(got, m);
            write(&slots, &m);
            assert_eq!(read(&slots).unwrap().0, one.wrapping_add(1));
            // A medio escribir no se lee.
            slots[SEQ].fetch_add(1, Ordering::Relaxed);
            assert!(read(&slots).is_none());
            assert!(read(&slots[..3]).is_none());
        }
    }
}

fn clean(v: f32, min: f32, max: f32, otherwise: f32) -> f32 {
    if v.is_finite() {
        v.clamp(min, max)
    } else {
        otherwise
    }
}

/// Frecuencia central de la banda `i` del espectro.
pub fn band_hz(i: usize) -> f32 {
    20.0 * 1000f32.powf((i as f32 + 0.5) / BANDS as f32)
}

/// Lo que mide dentro de la cadena (solo lo usa el efecto).
#[cfg(feature = "cadena")]
mod probe {
    use super::{BANDS, FLOOR_DB, Meters};

    const FFT_SIZE: usize = 2048;
    /// Suavizado del espectro.
    const SPECTRUM_S: f32 = 0.3;
    /// Cada cuánto salen medidas nuevas.
    const PUBLISH_S: f32 = 1.0 / 30.0;

    /// Lo que se suma en cada cuadro.
    #[derive(Debug, Clone, Copy)]
    pub(crate) enum Stat {
        Input,
        Output,
        NoiseIn,
        NoiseOut,
        GateIn,
        GateOut,
        DeessIn,
        DeessOut,
        LevelIn,
        LevelOut,
        LimiterIn,
        LimiterOut,
    }

    const STATS: usize = 12;

    /// Recoge las medidas dentro de la cadena. Apagado no hace nada (una
    /// comparación por llamada). Reserva solo al crearse.
    pub(crate) struct Probe {
        on: bool,
        publish_frames: u32,
        frames: u32,
        sums: [f64; STATS],
        gain_db: f32,
        // Espectro.
        re: Vec<f32>,
        im: Vec<f32>,
        window: Vec<f32>,
        cos: Vec<f32>,
        sin: Vec<f32>,
        filled: usize,
        /// Primer contenedor de cada banda (y el final de la última).
        edges: [usize; BANDS + 1],
        norm: f32,
        smooth_coef: f32,
        power: [f32; BANDS],
    }

    impl Probe {
        pub fn new(rate: f32) -> Self {
            let n = FFT_SIZE;
            let window: Vec<f32> = (0..n)
                .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos())
                .collect();
            let sum: f32 = window.iter().sum();
            let bin_hz = rate / n as f32;
            let mut edges = [0usize; BANDS + 1];
            for (i, e) in edges.iter_mut().enumerate() {
                let hz = 20.0 * 1000f32.powf(i as f32 / BANDS as f32);
                *e = ((hz / bin_hz).round() as usize).clamp(1, n / 2);
            }
            Self {
                on: false,
                publish_frames: (rate * PUBLISH_S).max(1.0) as u32,
                frames: 0,
                sums: [0.0; STATS],
                gain_db: 0.0,
                re: vec![0.0; n],
                im: vec![0.0; n],
                window,
                cos: (0..n / 2)
                    .map(|k| (std::f32::consts::TAU * k as f32 / n as f32).cos())
                    .collect(),
                sin: (0..n / 2)
                    .map(|k| (std::f32::consts::TAU * k as f32 / n as f32).sin())
                    .collect(),
                filled: 0,
                edges,
                // Una senoidal de amplitud A da (A·Σw/2)² en su contenedor.
                norm: (2.0 / sum).powi(2),
                smooth_coef: 1.0 - (-(n as f32 / rate) / SPECTRUM_S).exp(),
                power: [0.0; BANDS],
            }
        }

        pub fn set_on(&mut self, on: bool) {
            if on != self.on {
                self.on = on;
                self.clear();
            }
        }

        pub fn is_on(&self) -> bool {
            self.on
        }

        fn clear(&mut self) {
            self.frames = 0;
            self.sums = [0.0; STATS];
            self.filled = 0;
            self.power = [0.0; BANDS];
        }

        /// Suma la energía de un cuadro (media de los canales).
        #[inline]
        pub fn add(&mut self, stat: Stat, frame: &[f32]) {
            if self.on {
                let e: f32 = frame.iter().map(|x| x * x).sum::<f32>() / frame.len().max(1) as f32;
                self.sums[stat as usize] += f64::from(e);
            }
        }

        /// Fin de un cuadro.
        #[inline]
        pub fn frame_done(&mut self) {
            if self.on {
                self.frames += 1;
            }
        }

        pub fn set_gain(&mut self, db: f32) {
            self.gain_db = db;
        }

        /// Un cuadro para el espectro (se mezcla a mono).
        #[inline]
        pub fn spectrum(&mut self, frame: &[f32]) {
            if !self.on {
                return;
            }
            self.re[self.filled] = frame.iter().sum::<f32>() / frame.len().max(1) as f32;
            self.filled += 1;
            if self.filled == FFT_SIZE {
                self.filled = 0;
                self.analyze();
            }
        }

        fn analyze(&mut self) {
            for (x, w) in self.re.iter_mut().zip(&self.window) {
                *x *= w;
            }
            self.im.fill(0.0);
            fft(&mut self.re, &mut self.im, &self.cos, &self.sin);
            for b in 0..BANDS {
                let (from, to) = (self.edges[b], self.edges[b + 1].max(self.edges[b] + 1));
                let to = to.min(FFT_SIZE / 2);
                let from = from.min(to - 1);
                let p: f32 = (from..to)
                    .map(|k| self.re[k] * self.re[k] + self.im[k] * self.im[k])
                    .sum::<f32>()
                    / (to - from) as f32
                    * self.norm;
                let p = if p.is_finite() { p } else { 0.0 };
                self.power[b] += (p - self.power[b]) * self.smooth_coef;
            }
        }

        /// Las medidas, cuando ya pasó un rato desde las últimas.
        pub fn take(&mut self) -> Option<Meters> {
            if !self.on || self.frames < self.publish_frames {
                return None;
            }
            let n = f64::from(self.frames);
            let s = self.sums;
            let level = |i: Stat| energy_db(s[i as usize] / n);
            let cut = |a: Stat, b: Stat| {
                let (a, b) = (s[a as usize], s[b as usize]);
                if a > 1e-12 * n && b < a {
                    ((10.0 * (a / b.max(1e-30)).log10()) as f32).clamp(0.0, 120.0)
                } else {
                    0.0
                }
            };
            let mut spectrum = [FLOOR_DB; BANDS];
            for (d, p) in spectrum.iter_mut().zip(&self.power) {
                *d = energy_db(f64::from(*p));
            }
            let meters = Meters {
                input_db: level(Stat::Input),
                output_db: level(Stat::Output),
                noise_removed_db: cut(Stat::NoiseIn, Stat::NoiseOut),
                gate_in_db: level(Stat::GateIn),
                gate_db: cut(Stat::GateIn, Stat::GateOut),
                deess_db: cut(Stat::DeessIn, Stat::DeessOut),
                level_db: cut(Stat::LevelIn, Stat::LevelOut),
                gain_db: self.gain_db,
                limiter_db: cut(Stat::LimiterIn, Stat::LimiterOut),
                spectrum,
            };
            self.frames = 0;
            self.sums = [0.0; STATS];
            Some(meters)
        }
    }

    fn energy_db(e: f64) -> f32 {
        if e > 1e-10 {
            ((10.0 * e.log10()) as f32).max(FLOOR_DB)
        } else {
            FLOOR_DB
        }
    }

    /// FFT compleja de base 2, en el sitio. `cos` y `sin` traen
    /// cos/sin(2πk/n) para k < n/2.
    fn fft(re: &mut [f32], im: &mut [f32], cos: &[f32], sin: &[f32]) {
        let n = re.len();
        let mut j = 0;
        for i in 1..n {
            let mut bit = n >> 1;
            while j & bit != 0 {
                j ^= bit;
                bit >>= 1;
            }
            j |= bit;
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= n {
            let step = n / len;
            let half = len / 2;
            for start in (0..n).step_by(len) {
                for k in 0..half {
                    let (wr, wi) = (cos[k * step], -sin[k * step]);
                    let (a, b) = (start + k, start + k + half);
                    let xr = re[b] * wr - im[b] * wi;
                    let xi = re[b] * wi + im[b] * wr;
                    re[b] = re[a] - xr;
                    im[b] = im[a] - xi;
                    re[a] += xr;
                    im[a] += xi;
                }
            }
            len <<= 1;
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::meter::{BANDS, band_hz};

        const RATE: f32 = 48_000.0;

        #[test]
        fn apagado_no_mide() {
            let mut p = Probe::new(RATE);
            for _ in 0..48_000 {
                p.add(Stat::Input, &[0.5]);
                p.frame_done();
            }
            assert_eq!(p.take(), None);
        }

        #[test]
        fn mide_niveles_y_cortes() {
            let mut p = Probe::new(RATE);
            p.set_on(true);
            for i in 0..4_800 {
                let x = 0.1 * (i as f32 * 0.05).sin();
                p.add(Stat::Input, &[x]);
                p.add(Stat::GateIn, &[x]);
                p.add(Stat::GateOut, &[x * 0.1]);
                p.add(Stat::Output, &[x * 0.1]);
                p.frame_done();
            }
            let m = p.take().unwrap();
            assert!((m.input_db + 23.0).abs() < 0.5, "{}", m.input_db); // 0,1/√2
            assert!((m.gate_db - 20.0).abs() < 0.1, "{}", m.gate_db);
            assert_eq!(m.deess_db, 0.0);
            assert_eq!(p.take(), None, "ya las dio");
        }

        #[test]
        fn el_espectro_encuentra_un_tono() {
            let mut p = Probe::new(RATE);
            p.set_on(true);
            for i in 0..(RATE as usize * 2) {
                let x = 0.1 * (std::f32::consts::TAU * 1000.0 * i as f32 / RATE).sin();
                p.spectrum(&[x, x]);
                p.frame_done();
            }
            let m = p.take().unwrap();
            let loudest = (0..BANDS)
                .max_by(|a, b| m.spectrum[*a].total_cmp(&m.spectrum[*b]))
                .unwrap();
            let hz = band_hz(loudest);
            assert!((800.0..1250.0).contains(&hz), "{hz}");
            assert!(m.spectrum[loudest] > -40.0, "{}", m.spectrum[loudest]);
            assert!(m.spectrum[5] < -60.0, "graves: {}", m.spectrum[5]);
        }
    }
}

#[cfg(feature = "cadena")]
pub(crate) use probe::{Probe, Stat};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn las_palabras_van_y_vuelven() {
        let mut m = Meters::SILENT;
        m.input_db = -23.5;
        m.gain_db = -4.0;
        m.spectrum[10] = -40.0;
        assert_eq!(Meters::from_words(&m.to_words()), Some(m));
        assert_eq!(Meters::from_words(&[0; 3]), None);
    }

    #[test]
    fn lo_que_llega_de_fuera_se_acota() {
        let mut words = Meters::SILENT.to_words();
        words[0] = f32::NAN.to_bits();
        words[2] = 1e9f32.to_bits();
        words[FIELDS] = f32::INFINITY.to_bits();
        let m = Meters::from_words(&words).unwrap();
        assert_eq!(m.input_db, FLOOR_DB);
        assert_eq!(m.noise_removed_db, 120.0);
        assert_eq!(m.spectrum[0], FLOOR_DB);
    }
}
