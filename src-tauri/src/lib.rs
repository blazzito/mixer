//! Librería de Mixer: todo lo que comparten la app y los ejemplos.
//!
//! Reglas que el compilador hace cumplir:
//! - `unsafe` prohibido fuera de `audio/` (ahí se permite y cada bloque lleva `// SAFETY:`).
//! - Nada de `unwrap()` / `expect()` fuera de las pruebas.
#![deny(unsafe_code)]
#![deny(clippy::undocumented_unsafe_blocks)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

#[allow(unsafe_code)]
pub mod audio;
