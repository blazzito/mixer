//! Acceso a Core Audio de Windows.
//!
//! Este es el único módulo del proyecto con `unsafe`. Hacia fuera solo expone
//! tipos seguros: el resto del código nunca toca punteros ni HRESULT.
//!
//! Hilos: los objetos COM de aquí no son `Send`, así que el compilador impide
//! moverlos de hilo. Quien los use debe crear antes un [`ComThread`] en ese hilo.

mod com;
pub mod devices;
mod error;
pub mod icons;
pub mod notify;
pub mod policy;
pub mod process;
pub mod sessions;

pub use com::ComThread;
pub use error::AudioError;

/// Resultado de las operaciones de audio.
pub type AudioResult<T> = Result<T, AudioError>;
