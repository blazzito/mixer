//! Acceso a Core Audio de Windows.
//!
//! Este es el único módulo del proyecto con `unsafe`. Hacia fuera solo expone
//! tipos seguros: el resto del código nunca toca punteros ni HRESULT.
//!
//! Hilos: los objetos COM de aquí no son `Send`, así que el compilador impide
//! moverlos de hilo. Quien los use debe crear antes un [`ComThread`] en ese hilo.

pub mod beep;
mod com;
pub mod device_policy;
pub mod devices;
pub mod elevate;
pub mod endpoint;
mod error;
pub mod icons;
pub mod mic_hotkey;
pub mod notify;
pub mod policy;
pub mod process;
pub mod sessions;
pub mod volume_keys;
pub mod voz_meters;

pub use com::ComThread;
pub use error::AudioError;

/// Resultado de las operaciones de audio.
pub type AudioResult<T> = Result<T, AudioError>;
