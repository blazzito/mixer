//! Aviso en pantalla del atajo del micrófono: "Micrófono silenciado" o
//! "Micrófono activo" durante un momento, encima de todo (también de juegos
//! en pantalla completa en ventana; los de pantalla completa exclusiva no
//! dejan dibujar encima).
//!
//! En los modos de mantener pulsado el aviso se queda mientras se mantiene
//! el atajo ([`show`] con `hold`) y se va al soltar ([`hide`]); al
//! silenciar/activar se ve un momento y se va solo.
//!
//! La ventana nunca toma el foco ni recibe clics: el juego sigue recibiendo
//! todo. Se crea la primera vez que hace falta; su interfaz avisa con
//! `osd_ready` y entonces se muestra. Sus permisos (`capabilities/osd.json`)
//! solo dejan escuchar su evento y avisar que está lista.

use std::sync::Mutex;
use std::time::Duration;

use serde_json::json;
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

use crate::logs;
use crate::state::OsdPosition;

pub const OSD_WINDOW: &str = "osd";
const OSD_SHOW: &str = "osd-show";
const WIDTH: f64 = 236.0;
const HEIGHT: f64 = 52.0;
/// Separación con el borde del área de trabajo.
const MARGIN: f64 = 16.0;
const VISIBLE_FOR: Duration = Duration::from_millis(1300);

struct Osd {
    /// Lo último que hay que mostrar (también antes de que la interfaz cargue).
    /// (silenciado, posición, se queda hasta `hide`).
    pending: Option<(bool, OsdPosition, bool)>,
    /// La interfaz ya cargó y escucha `osd-show`.
    ready: bool,
    /// Cada aviso lo incrementa: solo el último oculta la ventana.
    generation: u64,
}

static OSD: Mutex<Osd> = Mutex::new(Osd {
    pending: None,
    ready: false,
    generation: 0,
});

/// Muestra el aviso (lo llama el motor tras cambiar el silencio). Con
/// `hold`, se queda hasta [`hide`].
pub fn show(app: &AppHandle, muted: bool, position: OsdPosition, hold: bool) {
    let Ok(mut osd) = OSD.lock() else {
        return;
    };
    osd.pending = Some((muted, position, hold));
    match app.get_webview_window(OSD_WINDOW) {
        Some(window) if osd.ready => present(app, &window, &mut osd),
        Some(_) => {} // aún cargando: se muestra en `ready`
        None => {
            let built =
                WebviewWindowBuilder::new(app, OSD_WINDOW, WebviewUrl::App("index.html".into()))
                    .title("Mixer")
                    .inner_size(WIDTH, HEIGHT)
                    .resizable(false)
                    .decorations(false)
                    .transparent(true)
                    .shadow(false)
                    .skip_taskbar(true)
                    .always_on_top(true)
                    .focusable(false)
                    .focused(false)
                    .visible(false)
                    .build();
            match built {
                Ok(window) => {
                    let _ = window.set_ignore_cursor_events(true);
                }
                Err(e) => logs::warn(&format!("No se pudo crear el aviso del micrófono: {e}")),
            }
        }
    }
}

/// Oculta el aviso ya (se soltó el atajo).
pub fn hide(app: &AppHandle) {
    let Ok(mut osd) = OSD.lock() else {
        return;
    };
    osd.pending = None;
    osd.generation += 1;
    if let Some(window) = app.get_webview_window(OSD_WINDOW) {
        let _ = window.hide();
    }
}

/// La interfaz del aviso ya cargó: si había uno pendiente, se muestra.
pub fn ready(app: &AppHandle) {
    let Ok(mut osd) = OSD.lock() else {
        return;
    };
    osd.ready = true;
    if let Some(window) = app.get_webview_window(OSD_WINDOW) {
        present(app, &window, &mut osd);
    }
}

fn present(app: &AppHandle, window: &WebviewWindow, osd: &mut Osd) {
    let Some((muted, position, hold)) = osd.pending.take() else {
        return;
    };
    place(app, window, position);
    let _ = window.emit_to(OSD_WINDOW, OSD_SHOW, json!({ "muted": muted }));
    let _ = window.show();
    osd.generation += 1;
    if hold {
        return;
    }
    let generation = osd.generation;
    let window = window.clone();
    std::thread::spawn(move || {
        std::thread::sleep(VISIBLE_FOR);
        if OSD.lock().is_ok_and(|osd| osd.generation == generation) {
            let _ = window.hide();
        }
    });
}

/// En el monitor del cursor (donde suele estar el juego).
fn place(app: &AppHandle, window: &WebviewWindow, position: OsdPosition) {
    let monitor = app
        .cursor_position()
        .ok()
        .and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten())
        .or_else(|| window.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        return;
    };
    let _ = window.set_size(LogicalSize::new(WIDTH, HEIGHT));
    let area = monitor.work_area();
    let scale = monitor.scale_factor();
    let w = (WIDTH * scale).round() as i32;
    let h = (HEIGHT * scale).round() as i32;
    let margin = (MARGIN * scale).round() as i32;
    let (left, top) = (area.position.x, area.position.y);
    let (width, height) = (area.size.width as i32, area.size.height as i32);
    let centered_x = left + (width - w) / 2;
    let (x, y) = match position {
        OsdPosition::TopCenter => (centered_x, top + margin * 2),
        OsdPosition::BottomCenter => (centered_x, top + height - h - margin * 4),
        OsdPosition::BottomRight | OsdPosition::Off => {
            (left + width - w - margin, top + height - h - margin)
        }
    };
    let _ = window.set_position(PhysicalPosition::new(x, y));
}
