//! Mezclas suaves para encender y apagar bloques sin clics (las comparten
//! Mejorar voz y Mejorar sonido).

/// Tiempo de las mezclas al cambiar un ajuste.
pub const FADE_S: f32 = 0.02;

/// Máximo de canales que manejan las cadenas (los cuadros se copian a la pila).
pub const MAX_CHANNELS: usize = 32;

/// Coeficiente por cuadro para [`FADE_S`].
pub fn fade_coef(rate: f32) -> f32 {
    1.0 - (-1.0 / (FADE_S * rate)).exp()
}

/// Proporción que se mueve hacia su objetivo con un polo.
#[derive(Debug, Clone, Copy)]
pub struct Mix {
    pub value: f32,
    pub target: f32,
}

impl Mix {
    pub fn new(target: f32) -> Self {
        Self {
            value: target,
            target,
        }
    }

    pub fn step(&mut self, coef: f32) -> f32 {
        self.value += (self.target - self.value) * coef;
        if (self.value - self.target).abs() < 1e-4 {
            self.value = self.target;
        }
        self.value
    }

    /// Quieta en cero: el bloque no hace nada y puede saltarse.
    pub fn idle(&self) -> bool {
        self.value == 0.0 && self.target == 0.0
    }
}

/// Pasa `frame` por `process` mezclado con lo que entró según `mix`.
pub fn blend(mix: &mut Mix, fade: f32, frame: &mut [f32], process: impl FnOnce(&mut [f32])) {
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
