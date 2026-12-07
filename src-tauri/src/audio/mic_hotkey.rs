//! Atajo de teclado del micrófono (lo elige el usuario en la configuración).
//!
//! Como el dial ([`super::volume_keys`]), usa `RegisterHotKey`: Windows solo
//! avisa de esa combinación y se la queda (no llega a otras apps). Para los
//! modos de mantener pulsado hace falta saber cuándo se suelta: mientras está
//! pulsada, un temporizador consulta cada 20 ms el estado de **esa** tecla
//! (`GetAsyncKeyState`), y de ninguna otra. No hay gancho de teclado.
//!
//! Corre en su propio hilo ("mic-hotkey"), sin COM.

use std::sync::Arc;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
    RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, KillTimer, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetTimer,
    WM_HOTKEY, WM_QUIT, WM_TIMER, WM_USER,
};

/// Id del atajo dentro de este hilo (solo hay uno).
const HOTKEY_ID: i32 = 1;
/// Cada cuánto se mira si la tecla sigue pulsada.
const RELEASE_POLL_MS: u32 = 20;

/// La combinación a registrar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Combo {
    /// Código de tecla virtual (ya validado en `state::MicHotkey::check`).
    pub key: u32,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

/// Se pulsó o se soltó la tecla del atajo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyEdge {
    Pressed,
    Released,
}

/// Destino de los avisos: debe ser rápido (el motor solo recibe un mensaje).
pub type HotkeySink = Arc<dyn Fn(HotkeyEdge) + Send + Sync>;

/// El atajo registrado; al soltarlo se quita y su hilo termina.
pub struct MicHotkey {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl MicHotkey {
    /// Registra el atajo. Falla si otra app ya usa esa combinación.
    pub fn start(combo: Combo, sink: HotkeySink) -> Result<Self, String> {
        let (ready_tx, ready_rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("mic-hotkey".into())
            .spawn(move || run(combo, &ready_tx, &sink))
            .map_err(|e| format!("No se pudo crear el hilo del atajo del micrófono: {e}"))?;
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
                Err("El hilo del atajo del micrófono terminó sin registrarlo.".into())
            }
        }
    }
}

impl Drop for MicHotkey {
    fn drop(&mut self) {
        // SAFETY: `thread_id` es el del hilo del atajo, que ya tiene cola de
        // mensajes (se creó antes de avisar que estaba listo). Si ya terminó,
        // la llamada solo falla.
        let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn modifiers(combo: Combo) -> HOT_KEY_MODIFIERS {
    // Sin repetición: mantenerla pulsada avisa una sola vez.
    let mut mods = MOD_NOREPEAT;
    if combo.ctrl {
        mods |= MOD_CONTROL;
    }
    if combo.alt {
        mods |= MOD_ALT;
    }
    if combo.shift {
        mods |= MOD_SHIFT;
    }
    mods
}

/// ¿Sigue pulsada la tecla? (bit alto del estado actual).
fn is_down(key: u32) -> bool {
    let Ok(vk) = i32::try_from(key) else {
        return false;
    };
    // SAFETY: solo lee el estado de esa tecla virtual; cualquier código es
    // válido (uno desconocido devuelve 0).
    let state = unsafe { GetAsyncKeyState(vk) };
    state < 0
}

/// Hilo del atajo: lo registra, atiende mensajes hasta WM_QUIT y lo quita.
fn run(combo: Combo, ready: &mpsc::Sender<Result<u32, String>>, sink: &HotkeySink) {
    // SAFETY: sin ventana, el atajo queda en la cola de este hilo.
    if let Err(e) = unsafe { RegisterHotKey(None, HOTKEY_ID, modifiers(combo), combo.key) } {
        let _ = ready.send(Err(format!(
            "Windows no dejó registrar el atajo del micrófono (¿otra app lo usa?): {e}"
        )));
        return;
    }
    let mut msg = MSG::default();
    // Crea la cola de mensajes del hilo antes de avisar: así el WM_QUIT de
    // `Drop` no se puede perder.
    // SAFETY: `msg` es un MSG válido y escribible; PM_NOREMOVE no saca nada.
    let _ = unsafe { PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE) };
    // SAFETY: sin argumentos.
    let _ = ready.send(Ok(unsafe { GetCurrentThreadId() }));
    // Temporizador activo mientras la tecla está pulsada (0 = ninguno).
    let mut timer = 0usize;
    // GetMessageW devuelve 0 con WM_QUIT y -1 si falla: en ambos casos se sale.
    // SAFETY: `msg` es un MSG válido y escribible.
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
        match msg.message {
            WM_HOTKEY if msg.wParam.0 == HOTKEY_ID as usize && timer == 0 => {
                sink(HotkeyEdge::Pressed);
                // SAFETY: temporizador de hilo (sin ventana ni función): llega
                // como WM_TIMER a esta cola.
                timer = unsafe { SetTimer(None, 0, RELEASE_POLL_MS, None) };
                if timer == 0 {
                    // Sin temporizador no se sabría cuándo se suelta.
                    sink(HotkeyEdge::Released);
                }
            }
            WM_TIMER if timer != 0 && msg.wParam.0 == timer && !is_down(combo.key) => {
                // SAFETY: `timer` lo creó SetTimer en este hilo, sin ventana.
                let _ = unsafe { KillTimer(None, timer) };
                timer = 0;
                sink(HotkeyEdge::Released);
            }
            _ => {}
        }
    }
    if timer != 0 {
        // SAFETY: como arriba.
        let _ = unsafe { KillTimer(None, timer) };
        sink(HotkeyEdge::Released);
    }
    // SAFETY: quita el atajo que este hilo registró; si no estaba, solo falla.
    let _ = unsafe { UnregisterHotKey(None, HOTKEY_ID) };
}
