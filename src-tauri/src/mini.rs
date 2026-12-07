//! Mezclador pequeño: una ventanita junto a la bandeja con el Maestro y los
//! canales (nombre, volumen y silencio), como el mezclador clásico de Windows.
//!
//! Se abre con un clic en el icono de la bandeja y se oculta al perder el
//! foco. Usa la misma interfaz que la ventana grande (`index.html`); la
//! interfaz elige qué mostrar por la etiqueta de la ventana. Sus permisos
//! están en `capabilities/mini.json` (solo leer el estado y cambiar volumen
//! y silencio).

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

use crate::logs;

pub const MINI_WINDOW: &str = "mini";
/// La interfaz del mezclador pequeño vuelve a pedir el estado y avisa su
/// tamaño (`mini_ready`); entonces se muestra.
const MINI_OPEN: &str = "mini-open";
/// Separación con el borde del área de trabajo (sobre la barra de tareas).
const MARGIN: f64 = 12.0;
/// Un clic en el icono justo después de que el mezclador se ocultara por
/// perder el foco (ese mismo clic se lo quitó) no lo vuelve a abrir.
const REOPEN_GUARD: Duration = Duration::from_millis(800);

static HIDDEN_AT: Mutex<Option<Instant>> = Mutex::new(None);

fn window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(MINI_WINDOW)
}

/// Clic simple en el icono: abre el mezclador pequeño, o lo cierra si está
/// abierto.
pub fn toggle(app: &AppHandle) {
    if let Some(window) = window(app) {
        if window.is_visible().unwrap_or(false) {
            hide(app);
            return;
        }
        let just_hidden = HIDDEN_AT
            .lock()
            .ok()
            .and_then(|at| *at)
            .is_some_and(|at| at.elapsed() < REOPEN_GUARD);
        if just_hidden {
            return;
        }
        // Ya existe: que se ponga al día y avise su tamaño.
        let _ = window.emit_to(MINI_WINDOW, MINI_OPEN, ());
        return;
    }
    // Se crea oculto; al cargar, la interfaz llama a `mini_ready`.
    let built = WebviewWindowBuilder::new(app, MINI_WINDOW, WebviewUrl::App("index.html".into()))
        .title("Mixer")
        .inner_size(400.0, 300.0)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .visible(false)
        .shadow(true)
        .build();
    if let Err(e) = built {
        logs::warn(&format!("No se pudo abrir el mezclador pequeño: {e}"));
    }
}

/// Oculta el mezclador pequeño.
pub fn hide(app: &AppHandle) {
    if let Some(window) = window(app) {
        let _ = window.hide();
        if let Ok(mut at) = HIDDEN_AT.lock() {
            *at = Some(Instant::now());
        }
    }
}

/// La interfaz ya pintó: se ajusta a su contenido, se coloca junto a la
/// bandeja (abajo a la derecha del monitor del cursor) y se muestra.
pub fn show(app: &AppHandle, width: f64, height: f64) {
    let Some(window) = window(app) else {
        return;
    };
    let _ = window.set_size(LogicalSize::new(width, height));
    let monitor = app
        .cursor_position()
        .ok()
        .and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten())
        .or_else(|| window.primary_monitor().ok().flatten());
    if let Some(monitor) = monitor {
        let area = monitor.work_area();
        let scale = monitor.scale_factor();
        let w = (width * scale).round() as i32;
        let h = (height * scale).round() as i32;
        let margin = (MARGIN * scale).round() as i32;
        let x = area.position.x + area.size.width as i32 - w - margin;
        let y = area.position.y + area.size.height as i32 - h - margin;
        let _ = window.set_position(PhysicalPosition::new(
            x.max(area.position.x),
            y.max(area.position.y),
        ));
    }
    let _ = window.show();
    let _ = window.set_focus();
}
