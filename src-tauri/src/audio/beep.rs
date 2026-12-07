//! Sonido corto al silenciar o activar el micrófono con el atajo (opcional).
//!
//! Dos tonos generados en memoria (WAV de 16 bits, sin archivos): agudo al
//! activar y grave al silenciar. Suenan por la salida predeterminada con
//! `PlaySoundW` en modo asíncrono; nada se graba ni se guarda.

use std::f32::consts::TAU;
use std::sync::OnceLock;

use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
use windows::core::PCWSTR;

const RATE: u32 = 44_100;
const LENGTH_MS: u32 = 70;
/// Fundido al empezar y al acabar, para que no haga clic.
const FADE_MS: u32 = 10;
const AMPLITUDE: f32 = 0.22;

static UNMUTED: OnceLock<Vec<u8>> = OnceLock::new();
static MUTED: OnceLock<Vec<u8>> = OnceLock::new();

/// WAV mono de 16 bits con un tono de `freq` Hz.
fn tone(freq: f32) -> Vec<u8> {
    let samples = RATE * LENGTH_MS / 1000;
    let fade = (RATE * FADE_MS / 1000) as f32;
    let data_len = samples * 2;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // tamaño del bloque fmt
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 2).to_le_bytes()); // bytes por segundo
    wav.extend_from_slice(&2u16.to_le_bytes()); // bytes por muestra
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits por muestra
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..samples {
        let t = i as f32 / RATE as f32;
        let from_end = (samples - i) as f32;
        let envelope = (i as f32 / fade).min(from_end / fade).min(1.0);
        let value = (TAU * freq * t).sin() * AMPLITUDE * envelope;
        let sample = (value * f32::from(i16::MAX)) as i16;
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    wav
}

/// Suena el tono de "activado" o de "silenciado". Si falla, no pasa nada.
pub fn play(muted: bool) {
    let wav = if muted {
        MUTED.get_or_init(|| tone(440.0))
    } else {
        UNMUTED.get_or_init(|| tone(880.0))
    };
    // SAFETY: con SND_MEMORY, el primer argumento apunta a un WAV completo en
    // memoria (no a texto). `wav` es estático: sigue vivo mientras suena en
    // segundo plano (SND_ASYNC).
    let _ = unsafe {
        PlaySoundW(
            PCWSTR(wav.as_ptr().cast()),
            None,
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_wav_tiene_cabecera_y_datos() {
        let wav = tone(440.0);
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        let data = u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]) as usize;
        assert_eq!(wav.len(), 44 + data);
        assert_eq!(data, (RATE * LENGTH_MS / 1000 * 2) as usize);
    }
}
