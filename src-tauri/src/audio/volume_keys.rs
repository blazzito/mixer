//! Teclas de volumen (el dial de unos audífonos o del teclado) hacia un canal.
//!
//! Registra VK_VOLUME_UP, VK_VOLUME_DOWN y VK_VOLUME_MUTE como atajos globales
//! (`RegisterHotKey`), con estos límites:
//! - solo existen mientras hay un canal marcado para el dial ([`VolumeKeys`]
//!   los quita al soltarse);
//! - Windows solo avisa de esas tres teclas y se las queda (no mueve su
//!   volumen); la app no ve ninguna otra tecla.
//!
//! Antes se usaba un gancho de teclado de bajo nivel, pero Windows no lo llama
//! mientras la ventana de Mixer tiene el foco (probado: la tecla llegaba al
//! gancho de otro proceso y no al nuestro), y además veía todas las teclas.
//!
//! No es audio, pero vive aquí porque `audio` es el único módulo con `unsafe`.
//! Los atajos sin ventana llegan como WM_HOTKEY a la cola del hilo que los
//! registró: corren en su propio hilo ("volume-keys"), sin COM.

use std::sync::Arc;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_HOTKEY, WM_QUIT, WM_USER,
};

const VK_VOLUME_MUTE: u32 = 0xAD;
const VK_VOLUME_DOWN: u32 = 0xAE;
const VK_VOLUME_UP: u32 = 0xAF;
const KEYS: [u32; 3] = [VK_VOLUME_UP, VK_VOLUME_DOWN, VK_VOLUME_MUTE];

/// Una tecla de volumen presionada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolumeKey {
    Up,
    Down,
    Mute,
}

impl VolumeKey {
    fn from_vk(vk: u32) -> Option<Self> {
        match vk {
            VK_VOLUME_UP => Some(Self::Up),
            VK_VOLUME_DOWN => Some(Self::Down),
            VK_VOLUME_MUTE => Some(Self::Mute),
            _ => None,
        }
    }
}

/// Destino de las teclas. Debe ser rápido y no entrar en pánico (el motor
/// solo recibe un mensaje por un canal).
pub type KeySink = Arc<dyn Fn(VolumeKey) + Send + Sync>;

/// Los atajos registrados; al soltarlo se quitan y su hilo termina.
pub struct VolumeKeys {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl VolumeKeys {
    /// Registra los atajos. Falla si Windows no lo permite (por ejemplo, si
    /// otra app ya los tiene).
    pub fn start(sink: KeySink) -> Result<Self, String> {
        let (ready_tx, ready_rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("volume-keys".into())
            .spawn(move || run(&ready_tx, &sink))
            .map_err(|e| format!("No se pudo crear el hilo de las teclas de volumen: {e}"))?;
        match ready_rx.recv() {
            Ok(Ok(thread_id)) => Ok(Self {
                thread_id,
                thread: Some(thread),
            }),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => {
                let _ = thread.join();
                Err("El hilo de las teclas de volumen terminó sin registrarlas.".into())
            }
        }
    }
}

impl Drop for VolumeKeys {
    fn drop(&mut self) {
        // SAFETY: `thread_id` es el del hilo de los atajos, que ya tiene cola
        // de mensajes (se creó antes de avisar que estaba listo). Si ya
        // terminó, la llamada solo falla.
        let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Quita los atajos de este hilo cuyo id (= código de tecla) esté en `keys`.
fn unregister(keys: &[u32]) {
    for &vk in keys {
        // SAFETY: sin ventana, quita el atajo `vk` de este hilo; si no estaba,
        // solo falla.
        let _ = unsafe { UnregisterHotKey(None, vk as i32) };
    }
}

/// Hilo de los atajos: los registra, atiende mensajes hasta WM_QUIT y los quita.
fn run(ready: &mpsc::Sender<Result<u32, String>>, sink: &KeySink) {
    for (i, &vk) in KEYS.iter().enumerate() {
        // SAFETY: sin ventana, el atajo queda en la cola de este hilo; el id
        // es el código de tecla, único entre los tres.
        if let Err(e) = unsafe { RegisterHotKey(None, vk as i32, HOT_KEY_MODIFIERS(0), vk) } {
            unregister(&KEYS[..i]);
            let _ = ready.send(Err(format!(
                "Windows no dejó registrar las teclas de volumen (¿otra app las usa?): {e}"
            )));
            return;
        }
    }
    let mut msg = MSG::default();
    // Crea la cola de mensajes del hilo antes de avisar: así el WM_QUIT de
    // `Drop` no se puede perder.
    // SAFETY: `msg` es un MSG válido y escribible; PM_NOREMOVE no saca nada.
    let _ = unsafe { PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE) };
    // SAFETY: sin argumentos.
    let _ = ready.send(Ok(unsafe { GetCurrentThreadId() }));
    // GetMessageW devuelve 0 con WM_QUIT y -1 si falla: en ambos casos se sale.
    // SAFETY: `msg` es un MSG válido y escribible.
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
        if msg.message == WM_HOTKEY
            && let Some(key) = u32::try_from(msg.wParam.0)
                .ok()
                .and_then(VolumeKey::from_vk)
        {
            sink(key);
        }
    }
    unregister(&KEYS);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_las_teclas_de_volumen() {
        assert_eq!(VolumeKey::from_vk(0xAF), Some(VolumeKey::Up));
        assert_eq!(VolumeKey::from_vk(0xAE), Some(VolumeKey::Down));
        assert_eq!(VolumeKey::from_vk(0xAD), Some(VolumeKey::Mute));
        // Medios (siguiente, anterior, play) y letras no.
        for vk in [0xB0, 0xB1, 0xB3, 0x41, 0x0D] {
            assert_eq!(VolumeKey::from_vk(vk), None);
        }
    }
}
