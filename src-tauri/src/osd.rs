//! Avisos en pantalla: el del atajo del micrófono ("Micrófono silenciado" o
//! "Micrófono activo") y el del volumen del canal que mueve el dial (número
//! grande y el nombre del canal), y el de un dispositivo que se conecta o se
//! desconecta. Salen durante un momento, encima de todo (también de juegos
//! en pantalla completa en ventana; los de pantalla completa exclusiva no
//! dejan dibujar encima).
//!
//! En los modos de mantener pulsado el aviso se queda mientras se mantiene
//! el atajo ([`show`] con `hold`) y se va al soltar ([`hide`]); al
//! silenciar/activar se ve un momento y se va solo. Si mientras se mantiene
//! el atajo sale el aviso del volumen, al irse este vuelve el del micrófono.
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
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, PhysicalSize, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder,
};

use crate::device_notice::DeviceOsd;
use crate::engine::VolumeOsd;
use crate::logs;
use crate::state::OsdPosition;

pub const OSD_WINDOW: &str = "osd";
const OSD_SHOW: &str = "osd-show";
/// Tamaño (px lógicos) de cada aviso.
const MIC_SIZE: (f64, f64) = (236.0, 52.0);
const VOLUME_SIZE: (f64, f64) = (168.0, 104.0);
/// Separación con el borde del área de trabajo.
const MARGIN: f64 = 16.0;
const VISIBLE_FOR: Duration = Duration::from_millis(1300);
/// El de dispositivos tiene más texto: ancho, alto y lo que suma cada renglón.
const DEVICE_SIZE: (f64, f64) = (340.0, 62.0);
const DEVICE_LINE: f64 = 20.0;
const DEVICE_VISIBLE_FOR: Duration = Duration::from_millis(4000);
/// Espera al cambiar de tipo de aviso, para que la interfaz lo dibuje.
const KIND_SWITCH: Duration = Duration::from_millis(60);

enum Notice {
    /// Con `hold`, se queda hasta `Hide` (se mantiene el atajo).
    Mic {
        muted: bool,
        hold: bool,
    },
    Volume(VolumeOsd),
    Device(DeviceOsd),
}

impl Notice {
    fn hold(&self) -> bool {
        matches!(self, Self::Mic { hold: true, .. })
    }

    fn size(&self) -> (f64, f64) {
        match self {
            Self::Mic { .. } => MIC_SIZE,
            Self::Volume(_) => VOLUME_SIZE,
            Self::Device(view) => {
                let lines = u8::from(view.sound.is_some()) + u8::from(view.mic.is_some());
                let (width, height) = DEVICE_SIZE;
                (width, height + DEVICE_LINE * f64::from(lines))
            }
        }
    }

    fn visible_for(&self) -> Duration {
        match self {
            Self::Device(_) => DEVICE_VISIBLE_FOR,
            _ => VISIBLE_FOR,
        }
    }

    fn payload(&self) -> serde_json::Value {
        match self {
            Self::Mic { muted, .. } => {
                json!({ "kind": "mic", "muted": muted, "lang": crate::i18n::code() })
            }
            Self::Volume(view) => json!({
                "kind": "volume",
                "name": view.name,
                "color": view.color,
                "volume": view.volume,
                "muted": view.muted,
                "light": view.light,
                "lang": crate::i18n::code(),
            }),
            Self::Device(view) => json!({
                "kind": "device",
                "connected": view.connected,
                "name": view.name,
                "device": view.device,
                "more": view.more,
                "sound": view.sound,
                "mic": view.mic,
                "light": view.light,
                "lang": crate::i18n::code(),
            }),
        }
    }
}

enum Command {
    Show {
        notice: Notice,
        position: OsdPosition,
    },
    Hide,
    /// Cambió el silencio del micrófono mientras se mantiene el atajo.
    HeldMuted(bool),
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

/// Muestra el aviso del micrófono. Con `hold`, se queda hasta [`hide`].
pub fn show(app: &AppHandle, muted: bool, position: OsdPosition, hold: bool) {
    post(
        app,
        Command::Show {
            notice: Notice::Mic { muted, hold },
            position,
        },
    );
}

/// Muestra el aviso de volumen de un canal (se va solo; cada paso del dial
/// lo renueva).
pub fn show_volume(app: &AppHandle, view: VolumeOsd, position: OsdPosition) {
    post(
        app,
        Command::Show {
            notice: Notice::Volume(view),
            position,
        },
    );
}

/// Muestra el aviso de un dispositivo conectado o desconectado.
pub fn show_device(app: &AppHandle, view: DeviceOsd, position: OsdPosition) {
    post(
        app,
        Command::Show {
            notice: Notice::Device(view),
            position,
        },
    );
}

/// Oculta el aviso ya (se soltó el atajo).
pub fn hide(app: &AppHandle) {
    post(app, Command::Hide);
}

/// El micrófono cambió de silencio (desde la ventana, la bandeja u otro
/// programa) mientras se mantiene el atajo: el aviso que se queda debe decir
/// lo actual, también cuando vuelve tras el del volumen.
pub fn held_muted(app: &AppHandle, muted: bool) {
    post(app, Command::HeldMuted(muted));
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
    pending: Option<(Notice, OsdPosition)>,
    ready: bool,
    /// Cada aviso o `Hide` lo incrementa: solo vence el último.
    generation: u64,
    /// El aviso del micrófono mientras se mantiene el atajo: si encima sale
    /// uno breve (el del volumen), al vencer vuelve este en vez de ocultarse.
    held: Option<(bool, OsdPosition)>,
    /// Lo que está en pantalla es `held` (y no un aviso breve).
    showing_held: bool,
    /// Tipo del último aviso dibujado, para no enseñar el anterior al cambiar.
    last_kind: Option<Kind>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Mic,
    Volume,
    Device,
}

impl Worker {
    fn new(app: AppHandle, own: Sender<Command>) -> Self {
        Self {
            app,
            own,
            pending: None,
            ready: false,
            generation: 0,
            held: None,
            showing_held: false,
            last_kind: None,
        }
    }

    fn run(mut self, rx: &mpsc::Receiver<Command>) {
        while let Ok(command) = rx.recv() {
            match command {
                Command::Show { notice, position } => {
                    if let Notice::Mic { muted, hold } = notice {
                        self.held = hold.then_some((muted, position));
                    }
                    self.pending = Some((notice, position));
                    self.present_or_create();
                }
                Command::Hide => {
                    self.held = None;
                    if matches!(self.pending, Some((Notice::Mic { hold: true, .. }, _))) {
                        self.pending = None;
                    }
                    // Un aviso breve encima (el del volumen) se va a su tiempo.
                    if self.showing_held {
                        self.showing_held = false;
                        self.generation += 1;
                        if let Some(window) = self.window() {
                            let _ = window.hide();
                        }
                    }
                }
                Command::HeldMuted(muted) => {
                    let Some((held, position)) = self.held else {
                        continue;
                    };
                    if held == muted {
                        continue;
                    }
                    self.held = Some((muted, position));
                    let notice = Notice::Mic { muted, hold: true };
                    if self.showing_held {
                        self.pending = Some((notice, position));
                        self.present_or_create();
                    } else if let Some((Notice::Mic { hold: true, .. }, _)) = self.pending {
                        // Aún no se mostró (la ventana se está creando).
                        self.pending = Some((notice, position));
                    }
                }
                Command::Ready => {
                    self.ready = true;
                    self.present_or_create();
                }
                Command::Expire(generation) if generation == self.generation => {
                    if let Some((muted, position)) = self.held {
                        let notice = Notice::Mic { muted, hold: true };
                        self.pending = Some((notice, position));
                        self.present_or_create();
                    } else if let Some(window) = self.window() {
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
                .inner_size(MIC_SIZE.0, MIC_SIZE.1)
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
            Err(e) => logs::warn(&format!("No se pudo crear la ventana de avisos: {e}")),
        }
    }

    fn present(&mut self, window: &WebviewWindow) {
        let Some((notice, position)) = self.pending.take() else {
            return;
        };
        let kind = match notice {
            Notice::Mic { .. } => Kind::Mic,
            Notice::Volume(_) => Kind::Volume,
            Notice::Device(_) => Kind::Device,
        };
        let visible = window.is_visible().unwrap_or(false);
        let switching = self.last_kind != Some(kind);
        if visible && switching {
            // Que no se vea el aviso anterior estirado al nuevo tamaño.
            let _ = window.hide();
        }
        self.place(window, position, notice.size());
        let _ = window.emit_to(OSD_WINDOW, OSD_SHOW, notice.payload());
        if switching || !visible {
            // Tiempo para que la interfaz dibuje lo nuevo antes de verse: si
            // no, al aparecer se vería un instante el aviso anterior (otro
            // tipo, u otro canal o estado). Si ya está a la vista, se
            // actualiza en su sitio.
            std::thread::sleep(KIND_SWITCH);
            self.last_kind = Some(kind);
        }
        let _ = window.show();
        self.generation += 1;
        self.showing_held = notice.hold();
        if notice.hold() {
            return;
        }
        let generation = self.generation;
        let own = self.own.clone();
        let visible_for = notice.visible_for();
        std::thread::spawn(move || {
            std::thread::sleep(visible_for);
            let _ = own.send(Command::Expire(generation));
        });
    }

    /// En el monitor del cursor (donde suele estar el juego).
    fn place(
        &self,
        window: &WebviewWindow,
        position: OsdPosition,
        (width_l, height_l): (f64, f64),
    ) {
        let app = &self.app;
        let monitor = app
            .cursor_position()
            .ok()
            .and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten())
            .or_else(|| window.primary_monitor().ok().flatten());
        let Some(monitor) = monitor else {
            // Sin monitor no hay posición, pero el tamaño sí debe cambiar.
            let _ = window.set_size(LogicalSize::new(width_l, height_l));
            return;
        };
        let area = monitor.work_area();
        let scale = monitor.scale_factor();
        let w = (width_l * scale).round().max(1.0) as i32;
        let h = (height_l * scale).round().max(1.0) as i32;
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
        // Primero se mueve y luego se cambia el tamaño: al pasar a un
        // monitor con otra escala, Windows reescala la ventana al moverla, y
        // eso deformaría un tamaño puesto antes. El tamaño va en píxeles
        // físicos del monitor de destino; al final se vuelve a colocar por si
        // el cambio de escala la movió.
        let target = PhysicalPosition::new(x, y);
        let _ = window.set_position(target);
        let _ = window.set_size(PhysicalSize::new(w as u32, h as u32));
        if window.outer_position().ok() != Some(target) {
            let _ = window.set_position(target);
        }
    }
}
