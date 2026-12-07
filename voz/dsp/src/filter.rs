//! Filtros de segundo orden (biquad) según el "Audio EQ Cookbook" de
//! R. Bristow-Johnson: los del ecualizador, el filtro de graves y el
//! de-esser.

/// Coeficientes de un biquad, ya normalizados.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coeffs {
    pub(crate) b0: f32,
    pub(crate) b1: f32,
    pub(crate) b2: f32,
    pub(crate) a1: f32,
    pub(crate) a2: f32,
}

/// Tipo de filtro de una banda del ecualizador.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// Campana: sube o baja alrededor de la frecuencia.
    Peak,
    /// Estante de graves: sube o baja todo lo que está por debajo.
    LowShelf,
    /// Estante de agudos: todo lo que está por encima.
    HighShelf,
    /// Corta lo que está por debajo (la ganancia no cuenta).
    LowCut,
    /// Corta lo que está por encima (la ganancia no cuenta).
    HighCut,
}

impl Shape {
    pub const ALL: [Shape; 5] = [
        Shape::Peak,
        Shape::LowShelf,
        Shape::HighShelf,
        Shape::LowCut,
        Shape::HighCut,
    ];

    /// Número con que se guarda en el registro.
    pub fn code(self) -> u32 {
        match self {
            Shape::Peak => 0,
            Shape::LowShelf => 1,
            Shape::HighShelf => 2,
            Shape::LowCut => 3,
            Shape::HighCut => 4,
        }
    }

    pub fn from_code(code: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.code() == code)
    }

    /// ¿Usa la ganancia? (los cortes no).
    pub fn has_gain(self) -> bool {
        matches!(self, Shape::Peak | Shape::LowShelf | Shape::HighShelf)
    }
}

impl Coeffs {
    /// Sin efecto: deja pasar todo igual.
    pub const IDENTITY: Coeffs = Coeffs {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
    };

    /// `None` si los parámetros no tienen sentido.
    pub fn new(shape: Shape, rate: f32, freq: f32, gain_db: f32, q: f32) -> Option<Self> {
        let valid = [rate, freq, gain_db, q].iter().all(|v| v.is_finite())
            && (8_000.0..=768_000.0).contains(&rate)
            && freq > 0.0
            && freq < rate * 0.49
            && q > 0.0
            && gain_db.abs() <= 48.0;
        if !valid {
            return None;
        }
        let w0 = 2.0 * std::f64::consts::PI * f64::from(freq) / f64::from(rate);
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * f64::from(q));
        let a = 10f64.powf(f64::from(gain_db) / 40.0);
        let (b0, b1, b2, a0, a1, a2) = match shape {
            Shape::Peak => (
                1.0 + alpha * a,
                -2.0 * cos,
                1.0 - alpha * a,
                1.0 + alpha / a,
                -2.0 * cos,
                1.0 - alpha / a,
            ),
            Shape::LowShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) - (a - 1.0) * cos + s),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                    a * ((a + 1.0) - (a - 1.0) * cos - s),
                    (a + 1.0) + (a - 1.0) * cos + s,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                    (a + 1.0) + (a - 1.0) * cos - s,
                )
            }
            Shape::HighShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) + (a - 1.0) * cos + s),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                    a * ((a + 1.0) + (a - 1.0) * cos - s),
                    (a + 1.0) - (a - 1.0) * cos + s,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos),
                    (a + 1.0) - (a - 1.0) * cos - s,
                )
            }
            Shape::LowCut => (
                (1.0 + cos) / 2.0,
                -(1.0 + cos),
                (1.0 + cos) / 2.0,
                1.0 + alpha,
                -2.0 * cos,
                1.0 - alpha,
            ),
            Shape::HighCut => (
                (1.0 - cos) / 2.0,
                1.0 - cos,
                (1.0 - cos) / 2.0,
                1.0 + alpha,
                -2.0 * cos,
                1.0 - alpha,
            ),
        };
        Some(Self {
            b0: (b0 / a0) as f32,
            b1: (b1 / a0) as f32,
            b2: (b2 / a0) as f32,
            a1: (a1 / a0) as f32,
            a2: (a2 / a0) as f32,
        })
    }

    /// Paso alto de Butterworth (Q = 0,707).
    pub fn high_pass(rate: f32, cutoff: f32) -> Option<Self> {
        Self::new(
            Shape::LowCut,
            rate,
            cutoff,
            0.0,
            std::f32::consts::FRAC_1_SQRT_2,
        )
    }

    /// Ganancia (en amplitud) a la frecuencia `freq`: para dibujar la curva
    /// y para las pruebas.
    pub fn magnitude(&self, rate: f32, freq: f32) -> f32 {
        let w = 2.0 * std::f64::consts::PI * f64::from(freq) / f64::from(rate);
        let (c1, s1) = (w.cos(), -w.sin());
        let (c2, s2) = ((2.0 * w).cos(), -(2.0 * w).sin());
        let (b0, b1, b2) = (f64::from(self.b0), f64::from(self.b1), f64::from(self.b2));
        let (a1, a2) = (f64::from(self.a1), f64::from(self.a2));
        let num = (b0 + b1 * c1 + b2 * c2, b1 * s1 + b2 * s2);
        let den = (1.0 + a1 * c1 + a2 * c2, a1 * s1 + a2 * s2);
        ((num.0.powi(2) + num.1.powi(2)) / (den.0.powi(2) + den.1.powi(2))).sqrt() as f32
    }
}

/// Por debajo de esto el estado del filtro se pone a cero: evita números
/// "denormales", que en algunas CPU hacen el cálculo muchísimo más lento.
const DENORMAL: f32 = 1.0e-20;

/// Estado de un biquad para un canal (forma directa II transpuesta).
#[derive(Debug, Clone, Copy, Default)]
pub struct State {
    z1: f32,
    z2: f32,
}

impl State {
    #[inline]
    pub fn tick(&mut self, c: &Coeffs, x: f32) -> f32 {
        let x = if x.is_finite() { x } else { 0.0 };
        let y = c.b0 * x + self.z1;
        self.z1 = c.b1 * x - c.a1 * y + self.z2;
        self.z2 = c.b2 * x - c.a2 * y;
        if self.z1.abs() < DENORMAL || !self.z1.is_finite() {
            self.z1 = 0.0;
        }
        if self.z2.abs() < DENORMAL || !self.z2.is_finite() {
            self.z2 = 0.0;
        }
        y
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    fn db(gain: f32) -> f32 {
        20.0 * gain.log10()
    }

    #[test]
    fn campana_sube_y_baja_donde_debe() {
        let up = Coeffs::new(Shape::Peak, RATE, 1_000.0, 6.0, 1.0).unwrap();
        assert!((db(up.magnitude(RATE, 1_000.0)) - 6.0).abs() < 0.05);
        assert!(db(up.magnitude(RATE, 100.0)).abs() < 0.3);
        let down = Coeffs::new(Shape::Peak, RATE, 3_000.0, -9.0, 2.0).unwrap();
        assert!((db(down.magnitude(RATE, 3_000.0)) + 9.0).abs() < 0.05);
    }

    #[test]
    fn estantes() {
        let low = Coeffs::new(Shape::LowShelf, RATE, 200.0, 6.0, 0.707).unwrap();
        assert!((db(low.magnitude(RATE, 30.0)) - 6.0).abs() < 0.3);
        assert!(db(low.magnitude(RATE, 5_000.0)).abs() < 0.2);
        let high = Coeffs::new(Shape::HighShelf, RATE, 8_000.0, -6.0, 0.707).unwrap();
        assert!((db(high.magnitude(RATE, 18_000.0)) + 6.0).abs() < 0.5);
        assert!(db(high.magnitude(RATE, 500.0)).abs() < 0.2);
    }

    #[test]
    fn cortes() {
        let low = Coeffs::new(Shape::LowCut, RATE, 100.0, 0.0, 0.707).unwrap();
        assert!(db(low.magnitude(RATE, 25.0)) < -20.0);
        assert!(db(low.magnitude(RATE, 2_000.0)).abs() < 0.1);
        let high = Coeffs::new(Shape::HighCut, RATE, 8_000.0, 0.0, 0.707).unwrap();
        assert!(db(high.magnitude(RATE, 20_000.0)) < -12.0);
        assert!(db(high.magnitude(RATE, 1_000.0)).abs() < 0.1);
    }

    #[test]
    fn la_respuesta_calculada_coincide_con_la_real() {
        let c = Coeffs::new(Shape::Peak, RATE, 2_000.0, 8.0, 1.5).unwrap();
        let mut state = State::default();
        let mut peak = 0.0_f32;
        for n in 0..RATE as usize {
            let x = (2.0 * std::f32::consts::PI * 2_000.0 * n as f32 / RATE).sin();
            let y = state.tick(&c, x);
            if n > RATE as usize / 2 {
                peak = peak.max(y.abs());
            }
        }
        assert!((peak - c.magnitude(RATE, 2_000.0)).abs() < 0.01);
    }

    #[test]
    fn parametros_invalidos_y_codigos() {
        assert!(Coeffs::new(Shape::Peak, RATE, 30_000.0, 0.0, 1.0).is_none());
        assert!(Coeffs::new(Shape::Peak, RATE, 1_000.0, 0.0, 0.0).is_none());
        assert!(Coeffs::new(Shape::Peak, RATE, f32::NAN, 0.0, 1.0).is_none());
        for shape in Shape::ALL {
            assert_eq!(Shape::from_code(shape.code()), Some(shape));
        }
        assert_eq!(Shape::from_code(99), None);
    }
}
