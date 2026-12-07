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
//!
//! Todo el trabajo con la ventana ocurre en un hilo propio ("osd"), en el
//! orden en que llegan las órdenes: el motor solo le manda un mensaje y nunca
//! espera al hilo principal (al salir, el principal espera al motor).

use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, OnceLock};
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

enum Command {
    Show {
        muted: bool,
        position: OsdPosition,
        hold: bool,
    },
    Hide,
    /// La interfaz ya cargó y escucha `osd-show`.
    Ready,
    /// Venció el tiempo de un aviso breve (solo cuenta si es el último).
    Expire(u64),
}

static WORKER: OnceLock<Mutex<Sender<Command>>> = OnceLock::new();

fn post(app: &AppHandle, command: Command) {
    let sender = WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        let app = app.clone();
        let own = tx.clone();
        let spawned = std::thread::Builder::new()
            .name("osd".into())
            .spawn(move || Worker::new(app, own).run(&rx));
        if let Err(e) = spawned {
            logs::warn(&format!("No se pudo crear el hilo del aviso: {e}"));
        }
        Mutex::new(tx)
    });
    if let Ok(sender) = sender.lock() {
        let _ = sender.send(command);
    }
}

/// Muestra el aviso. Con `hold`, se queda hasta [`hide`].
pub fn show(app: &AppHandle, muted: bool, position: OsdPosition, hold: bool) {
    post(
        app,
        Command::Show {
            muted,
            position,
            hold,
        },
    );
}

/// Oculta el aviso ya (se soltó el atajo).
pub fn hide(app: &AppHandle) {
    post(app, Command::Hide);
}

/// La interfaz del aviso ya cargó: si había uno pendiente, se muestra.
pub fn ready(app: &AppHandle) {
    post(app, Command::Ready);
}

struct Worker {
    app: AppHandle,
    /// Para que el temporizador de un aviso breve avise al vencer.
    own: Sender<Command>,
    /// Lo que hay que mostrar en cuanto la interfaz esté lista.
    pending: Option<(bool, OsdPosition, bool)>,
    ready: bool,
    /// Cada aviso o `Hide` lo incrementa: solo vence el último.
    generation: u64,
}

impl Worker {
    fn new(app: AppHandle, own: Sender<Command>) -> Self {
        Self {
            app,
            own,
            pending: None,
            ready: false,
            generation: 0,
        }
    }

    fn run(mut self, rx: &mpsc::Receiver<Command>) {
        while let Ok(command) = rx.recv() {
            match command {
                Command::Show {
                    muted,
                    position,
                    hold,
                } => {
                    self.pending = Some((muted, position, hold));
                    self.present_or_create();
                }
                Command::Hide => {
                    self.pending = None;
                    self.generation += 1;
                    if let Some(window) = self.window() {
                        let _ = window.hide();
                    }
                }
                Command::Ready => {
                    self.ready = true;
                    self.present_or_create();
                }
                Command::Expire(generation) if generation == self.generation => {
                    if let Some(window) = self.window() {
                        let _ = window.hide();
                    }
                }
                Command::Expire(_) => {}
            }
        }
    }

    fn window(&self) -> Option<WebviewWindow> {
        self.app.get_webview_window(OSD_WINDOW)
    }

    fn present_or_create(&mut self) {
        match self.window() {
            Some(window) if self.ready => self.present(&window),
            Some(_) => {} // aún cargando: se muestra con `Ready`
            None if self.pending.is_some() => self.create(),
            None => {}
        }
    }

    fn create(&self) {
        let built =
            WebviewWindowBuilder::new(&self.app, OSD_WINDOW, WebviewUrl::App("index.html".into()))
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

    fn present(&mut self, window: &WebviewWindow) {
        let Some((muted, position, hold)) = self.pending.take() else {
            return;
        };
        self.place(window, position);
        let _ = window.emit_to(OSD_WINDOW, OSD_SHOW, json!({ "muted": muted }));
        let _ = window.show();
        self.generation += 1;
        if hold {
            return;
        }
        let generation = self.generation;
        let own = self.own.clone();
        std::thread::spawn(move || {
            std::thread::sleep(VISIBLE_FOR);
            let _ = own.send(Command::Expire(generation));
        });
    }

    /// En el monitor del cursor (donde suele estar el juego).
    fn place(&self, window: &WebviewWindow, position: OsdPosition) {
        let app = &self.app;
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
}
