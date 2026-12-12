//! Ícono de la bandeja y la ventana principal (mostrar, ocultar, inicio).
//!
//! Menú: Abrir Mixer · Silenciar Maestro · Iniciar con Windows · Iniciar
//! minimizado · Configuración… · Buscar actualizaciones… · Restablecer audio de Windows… ·
//! Salir. Clic izquierdo en el
//! ícono abre la ventana. Con el Maestro en silencio el ícono sale tachado.
//! Abajo a la derecha lleva una insignia del micrófono: verde mientras otra
//! app lo usa, roja y tachada si está silenciado.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use crate::autostart;
use crate::engine::{EngineHandle, Request};
use crate::logs;
use crate::state::{Settings, SettingsPatch, Theme, WindowState};
use crate::tr;
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Runtime, Window, Wry};

/// Evento para la ventana: pedir confirmación antes de restablecer.
pub const CONFIRM_RESET: &str = "confirm-reset";
/// Evento para la ventana: abrir la configuración.
pub const OPEN_SETTINGS: &str = "open-settings";
/// Evento para la ventana: los ajustes cambiaron (p. ej. desde la bandeja).
pub const SETTINGS_CHANGED: &str = "settings-changed";
/// Argumento con el que Windows arranca Mixer al iniciar sesión.
pub const AUTOSTART_ARG: &str = "--autostart";

const MAIN_WINDOW: &str = "main";

/// Insignia del micrófono en el ícono de la bandeja.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MicBadge {
    /// Sin micrófono, o sin silenciar y sin que ninguna app lo use.
    #[default]
    None,
    /// Alguna app (no Mixer) lo está usando y no está silenciado.
    InUse,
    /// Silenciado (se use o no).
    Muted,
}

impl MicBadge {
    /// Desde el estado del micrófono que el motor manda a la ventana.
    pub fn from_mic(payload: &serde_json::Value) -> Self {
        if payload["defaultDeviceId"].is_null() {
            Self::None
        } else if payload["muted"].as_bool().unwrap_or(false) {
            Self::Muted
        } else if payload["apps"].as_array().is_some_and(|a| !a.is_empty()) {
            Self::InUse
        } else {
            Self::None
        }
    }
}

/// Lo que muestra el ícono ahora.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Shown {
    master_muted: bool,
    mic: MicBadge,
}

impl Shown {
    fn tooltip(self) -> String {
        let mut text = String::from("Mixer");
        if self.master_muted {
            text.push_str(tr!(" · Maestro silenciado", " · Master muted"));
        }
        match self.mic {
            MicBadge::None => {}
            MicBadge::InUse => text.push_str(tr!(" · micrófono en uso", " · microphone in use")),
            MicBadge::Muted => text.push_str(tr!(" · micrófono silenciado", " · microphone muted")),
        }
        text
    }
}

/// Texto de cada opción del menú, en el idioma en uso.
fn label(id: &str) -> &'static str {
    match id {
        "show" => tr!("Abrir Mixer", "Open Mixer"),
        "mini" => tr!("Mezclador rápido", "Quick mixer"),
        "mute" => tr!("Silenciar Maestro", "Mute Master"),
        "autostart" => tr!("Iniciar con Windows", "Start with Windows"),
        "minimized" => tr!("Iniciar minimizado", "Start minimized"),
        "settings" => tr!("Configuración…", "Settings…"),
        "updates" => tr!("Buscar actualizaciones…", "Check for updates…"),
        "reset" => tr!("Restablecer audio de Windows…", "Reset Windows audio…"),
        "quit" => tr!("Salir", "Quit"),
        _ => "",
    }
}

/// Lo que hay que actualizar de la bandeja cuando cambia el estado.
pub struct Tray {
    icon: TrayIcon<Wry>,
    normal: Image<'static>,
    mute_item: CheckMenuItem<Wry>,
    autostart_item: CheckMenuItem<Wry>,
    minimized_item: CheckMenuItem<Wry>,
    /// Las opciones sin casilla, para cambiarles el idioma.
    items: Vec<MenuItem<Wry>>,
    /// Ajustes vigentes (copia de los del motor, para comparar al cambiarlos).
    settings: Mutex<Settings>,
    /// Lo mostrado: el Maestro y el micrófono avisan en cada cambio y la
    /// bandeja solo se toca cuando cambia esto.
    shown: Mutex<Shown>,
}

impl Tray {
    pub fn settings(&self) -> Settings {
        // Un lock envenenado conserva los datos: mejor esos que los valores
        // por defecto (que activarían el inicio con Windows sin pedirlo).
        match self.settings.lock() {
            Ok(settings) => settings.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Pone los checks del menú como dicen los ajustes, sin esperar al hilo
    /// principal (se puede llamar desde cualquier hilo).
    fn show_settings(&self, settings: &Settings) {
        let (autostart, minimized) = (self.autostart_item.clone(), self.minimized_item.clone());
        let (on, min) = (settings.start_with_windows, settings.start_minimized);
        let _ = self.icon.app_handle().run_on_main_thread(move || {
            let _ = autostart.set_checked(on);
            let _ = minimized.set_checked(min);
            // "Minimizado" solo aplica al iniciar con Windows.
            let _ = minimized.set_enabled(on);
        });
    }

    /// Otro idioma: los textos del menú y el del ícono.
    pub fn retranslate(&self) {
        let checks = [
            self.mute_item.clone(),
            self.autostart_item.clone(),
            self.minimized_item.clone(),
        ];
        let items = self.items.clone();
        let icon = self.icon.clone();
        let shown = match self.shown.lock() {
            Ok(guard) => *guard,
            Err(poisoned) => *poisoned.into_inner(),
        };
        let _ = self.icon.app_handle().run_on_main_thread(move || {
            for item in &checks {
                let _ = item.set_text(label(item.id().as_ref()));
            }
            for item in &items {
                let _ = item.set_text(label(item.id().as_ref()));
            }
            let _ = icon.set_tooltip(Some(shown.tooltip()));
        });
    }

    /// Antes de que el actualizador cierre Mixer (y de vuelta si falla).
    pub fn set_visible(&self, visible: bool) {
        let _ = self.icon.set_visible(visible);
    }

    /// Silencio del Maestro. Se llama desde el hilo del motor: no espera al
    /// hilo principal (la bandeja se actualiza allí cuando pueda).
    pub fn set_muted(&self, muted: bool) {
        self.update(|s| s.master_muted = muted);
    }

    /// Insignia del micrófono (en uso, silenciado o ninguna).
    pub fn set_mic(&self, badge: MicBadge) {
        self.update(|s| s.mic = badge);
    }

    fn update(&self, change: impl FnOnce(&mut Shown)) {
        let shown = {
            let mut guard = match self.shown.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            let before = *guard;
            change(&mut guard);
            if *guard == before {
                return;
            }
            *guard
        };
        let image = tray_image(&self.normal, shown);
        let (icon, item) = (self.icon.clone(), self.mute_item.clone());
        let _ = self.icon.app_handle().run_on_main_thread(move || {
            let _ = icon.set_icon(Some(image));
            let _ = icon.set_tooltip(Some(shown.tooltip()));
            let _ = item.set_checked(shown.master_muted);
        });
    }
}

/// El ícono para un estado: tachado si el Maestro está silenciado y con la
/// insignia del micrófono abajo a la derecha.
fn tray_image(normal: &Image<'_>, shown: Shown) -> Image<'static> {
    let base = if shown.master_muted {
        crossed_out(normal)
    } else {
        normal.clone().to_owned()
    };
    match shown.mic {
        MicBadge::None => base,
        MicBadge::InUse => with_mic_badge(&base, false),
        MicBadge::Muted => with_mic_badge(&base, true),
    }
}

pub fn create(app: &AppHandle, settings: &Settings, muted: bool) -> tauri::Result<Tray> {
    let normal = app
        .default_window_icon()
        .map(|icon| icon.clone().to_owned())
        .ok_or_else(|| tauri::Error::AssetNotFound("ícono de la app".into()))?;
    let initial = Shown {
        master_muted: muted,
        mic: MicBadge::None,
    };

    let mute_item = CheckMenuItem::with_id(app, "mute", label("mute"), true, muted, None::<&str>)?;
    let autostart_item = CheckMenuItem::with_id(
        app,
        "autostart",
        label("autostart"),
        true,
        settings.start_with_windows,
        None::<&str>,
    )?;
    let minimized_item = CheckMenuItem::with_id(
        app,
        "minimized",
        label("minimized"),
        settings.start_with_windows,
        settings.start_minimized,
        None::<&str>,
    )?;
    let item = |id: &str| MenuItem::with_id(app, id, label(id), true, None::<&str>);
    let (show, mini, settings_item, updates, reset, quit) = (
        item("show")?,
        item("mini")?,
        item("settings")?,
        item("updates")?,
        item("reset")?,
        item("quit")?,
    );
    let menu = Menu::with_items(
        app,
        &[
            &show,
            &mini,
            &PredefinedMenuItem::separator(app)?,
            &mute_item,
            &PredefinedMenuItem::separator(app)?,
            &autostart_item,
            &minimized_item,
            &settings_item,
            &updates,
            &reset,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;
    let items = vec![show, mini, settings_item, updates, reset, quit];

    let (mute, autostart, minimized) = (
        mute_item.clone(),
        autostart_item.clone(),
        minimized_item.clone(),
    );
    let icon = TrayIconBuilder::with_id("main")
        .icon(tray_image(&normal, initial))
        .tooltip(initial.tooltip())
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "show" => show_main(app),
            "mini" => {
                // Crear una ventana con WebView desde este hilo (el principal)
                // puede bloquear la app en Windows: se hace desde otro.
                let app = app.clone();
                std::thread::spawn(move || crate::mini::toggle(&app));
            }
            "mute" => {
                // El check lo pone la respuesta del motor (`set_muted`): si el
                // motor no está, no queda marcado algo que no pasó.
                let muted = mute.is_checked().unwrap_or(false);
                let _ = mute.set_checked(!muted);
                post(app, Request::SetMasterMuted { muted });
            }
            "autostart" | "minimized" => {
                let Some(tray) = app.try_state::<Tray>() else {
                    return;
                };
                let mut next = tray.settings();
                if event.id().as_ref() == "autostart" {
                    next.start_with_windows = autostart.is_checked().unwrap_or(false);
                } else {
                    next.start_minimized = minimized.is_checked().unwrap_or(false);
                }
                if let Err(e) = apply_settings(app, next) {
                    logs::warn(&e);
                }
            }
            "settings" => {
                show_main(app);
                let _ = app.emit_to(MAIN_WINDOW, OPEN_SETTINGS, ());
            }
            "updates" => crate::updater::check(app),
            "reset" => {
                show_main(app);
                let _ = app.emit_to(MAIN_WINDOW, CONFIRM_RESET, ());
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| match event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } => single_click(tray.app_handle()),
            TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } => {
                // Anula el clic simple que aún espera y el que llega al soltar.
                CLICKS.fetch_add(1, Ordering::Relaxed);
                SKIP_NEXT_UP.store(true, Ordering::Relaxed);
                show_main(tray.app_handle());
            }
            _ => {}
        })
        .build(app)?;

    Ok(Tray {
        icon,
        normal,
        mute_item,
        autostart_item,
        minimized_item,
        items,
        settings: Mutex::new(settings.clone()),
        shown: Mutex::new(initial),
    })
}

fn post(app: &AppHandle, request: Request) {
    if let Some(engine) = app.try_state::<EngineHandle>() {
        engine.post(request);
    }
}

/// Cambia los ajustes (desde la bandeja o desde la ventana): inicio con
/// Windows en el registro, checks del menú, tema de la ventana, config y
/// aviso a la ventana. Si falla el registro no cambia nada.
pub fn apply_settings(app: &AppHandle, next: Settings) -> Result<(), String> {
    let tray = app
        .try_state::<Tray>()
        .ok_or(tr!("La bandeja no está lista", "The tray isn't ready"))?;
    let current = tray.settings();
    if next.start_with_windows != current.start_with_windows
        && let Err(e) = set_autostart(next.start_with_windows)
    {
        tray.show_settings(&current);
        return Err(e);
    }
    if next.tray_visible != current.tray_visible
        && let Some(visible) = next.tray_visible
    {
        crate::tray_pin::set(visible)?;
    }
    match tray.settings.lock() {
        Ok(mut stored) => *stored = next.clone(),
        Err(poisoned) => *poisoned.into_inner() = next.clone(),
    }
    tray.show_settings(&next);
    if next.theme != current.theme {
        apply_theme(app, next.theme);
    }
    if crate::i18n::set(next.language) {
        tray.retranslate();
        let _ = app.emit(crate::i18n::LANGUAGE_CHANGED, crate::i18n::code());
    }
    let _ = app.emit_to(MAIN_WINDOW, SETTINGS_CHANGED, &next);
    post(app, Request::SetSettings { settings: next });
    Ok(())
}

/// Cambio parcial desde la ventana de configuración.
pub fn patch_settings(app: &AppHandle, patch: SettingsPatch) -> Result<(), String> {
    let current = app
        .try_state::<Tray>()
        .ok_or("La bandeja no está lista")?
        .settings();
    apply_settings(app, patch.apply(&current))
}

/// Tema de la ventana (barra de título y Mica); los colores los pone la interfaz.
pub fn apply_theme(app: &AppHandle, theme: Theme) {
    let Some(window) = app.get_webview_window(MAIN_WINDOW) else {
        return;
    };
    let theme = match theme {
        Theme::Dark => tauri::Theme::Dark,
        Theme::Light => tauri::Theme::Light,
    };
    let target = window.clone();
    let _ = window.run_on_main_thread(move || {
        let _ = target.set_theme(Some(theme));
    });
}

/// El usuario cambió "Iniciar con Windows". En desarrollo no se toca el
/// registro: registraría el .exe de `target\debug`.
fn set_autostart(enabled: bool) -> Result<(), String> {
    if cfg!(debug_assertions) {
        return Ok(());
    }
    autostart::set(enabled)
}

/// Al arrancar: la opción según la config y lo que decidió el usuario en
/// Windows (ver `autostart::reconcile`). En desarrollo, lo que diga la config.
pub fn reconcile_autostart(wanted: bool) -> bool {
    if cfg!(debug_assertions) {
        return wanted;
    }
    autostart::reconcile(wanted).unwrap_or_else(|e| {
        logs::warn(&e);
        wanted
    })
}

// --- Clics en el icono ------------------------------------------------------------

/// Windows manda, en un doble clic: clic (al soltar), doble clic y otro clic
/// al soltar. El clic simple espera este tiempo (el de doble clic por
/// defecto de Windows) para saber si viene un doble clic.
const DOUBLE_CLICK_WAIT: Duration = Duration::from_millis(500);
/// Cada clic o doble clic lo incrementa: un clic simple pendiente solo actúa
/// si nadie más hizo clic mientras esperaba.
static CLICKS: AtomicU64 = AtomicU64::new(0);
/// El clic al soltar que sigue a un doble clic no cuenta.
static SKIP_NEXT_UP: AtomicBool = AtomicBool::new(false);

fn single_click(app: &AppHandle) {
    if SKIP_NEXT_UP.swap(false, Ordering::Relaxed) {
        return;
    }
    let click = CLICKS.fetch_add(1, Ordering::Relaxed) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(DOUBLE_CLICK_WAIT);
        if CLICKS.load(Ordering::Relaxed) == click {
            crate::mini::toggle(&app);
        }
    });
}

// --- Ventana -------------------------------------------------------------------

/// Muestra, restaura y enfoca la ventana principal.
pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        crate::sync_levels(app, true, false);
    }
}

/// Al arrancar, la ventana se muestra cuando la interfaz avisa que ya pintó
/// (`window_ready`), o a los 3 s si no avisa (para no quedar invisible).
static SHOW_PENDING: AtomicBool = AtomicBool::new(false);
const READY_FALLBACK: std::time::Duration = std::time::Duration::from_secs(3);

pub fn show_once_ready(app: &AppHandle) {
    SHOW_PENDING.store(true, Ordering::Release);
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(READY_FALLBACK);
        show_when_ready(&app);
    });
}

pub fn show_when_ready(app: &AppHandle) {
    if SHOW_PENDING.swap(false, Ordering::AcqRel) {
        show_main(app);
    }
}

/// Cerrar la ventana solo la oculta: Mixer sigue en la bandeja.
pub fn hide_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.hide();
        crate::sync_levels(app, false, false);
    }
}

/// Pone la ventana donde estaba, si ese sitio sigue en algún monitor
/// conectado (si no, queda centrada con el tamaño inicial).
pub fn restore_window(app: &AppHandle, state: WindowState) {
    let Some(window) = app.get_webview_window(MAIN_WINDOW) else {
        return;
    };
    // Basta con que la franja de la barra de título caiga en un monitor.
    let on_screen = window
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .any(|monitor| {
            let (pos, size) = (monitor.position(), monitor.size());
            let right = pos
                .x
                .saturating_add(i32::try_from(size.width).unwrap_or(i32::MAX));
            let bottom = pos
                .y
                .saturating_add(i32::try_from(size.height).unwrap_or(i32::MAX));
            state.x.saturating_add(120) > pos.x
                && state.x < right.saturating_sub(120)
                && state.y >= pos.y.saturating_sub(8)
                && state.y < bottom.saturating_sub(40)
        });
    if !on_screen {
        return;
    }
    // Primero la posición: si el monitor tiene otra escala, Windows reajusta
    // el tamaño al llegar, y el tamaño guardado se pone después.
    let _ = window.set_position(PhysicalPosition::new(state.x, state.y));
    let _ = window.set_size(PhysicalSize::new(state.width, state.height));
    if state.maximized {
        let _ = window.maximize();
    }
}

/// Manda al motor la geometría actual (él la guarda con retardo, junto al
/// resto de la config). Minimizada u oculta no se guarda.
pub fn remember_window<R: Runtime>(window: &Window<R>) {
    if window.is_minimized().unwrap_or(true) || !window.is_visible().unwrap_or(false) {
        return;
    }
    let (Ok(position), Ok(size)) = (window.outer_position(), window.inner_size()) else {
        return;
    };
    let state = WindowState {
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
        maximized: window.is_maximized().unwrap_or(false),
    };
    if let Some(engine) = window.try_state::<EngineHandle>() {
        engine.post(Request::SetWindowState { state });
    }
}

// --- Ícono tachado ---------------------------------------------------------------

/// Copia del ícono con una barra roja en diagonal (con borde oscuro para que
/// se vea sobre barras de tareas claras u oscuras).
fn crossed_out(icon: &Image<'_>) -> Image<'static> {
    let (width, height) = (icon.width(), icon.height());
    let mut rgba = icon.rgba().to_vec();
    let size = width.min(height) as f32;
    let (bar, border) = (size * 0.09, size * 0.05);
    let (start, end) = (size * 0.12, size * 0.88);
    for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = (i as u32 % width) as f32 + 0.5;
        let y = (i as u32 / width) as f32 + 0.5;
        // Distancia a la diagonal de arriba-izquierda a abajo-derecha.
        let along = (x + y) / 2.0;
        if along < start || along > end {
            continue;
        }
        let distance = (x - y).abs() / std::f32::consts::SQRT_2;
        let color: Option<[u8; 4]> = if distance <= bar {
            Some([0xE5, 0x48, 0x4D, 0xFF])
        } else if distance <= bar + border {
            Some([0x11, 0x13, 0x16, 0xFF])
        } else {
            None
        };
        if let Some(color) = color {
            pixel.copy_from_slice(&color);
        }
    }
    Image::new_owned(rgba, width, height)
}

// --- Insignia del micrófono -------------------------------------------------------

const BADGE_GREEN: [f32; 3] = [52.0, 199.0, 120.0];
const BADGE_RED: [f32; 3] = [229.0, 72.0, 77.0];
const BADGE_RING: [f32; 3] = [17.0, 19.0, 22.0];
const BADGE_WHITE: [f32; 3] = [255.0, 255.0, 255.0];

/// Copia del ícono con un círculo abajo a la derecha y un micrófono blanco:
/// verde en uso, rojo y tachado si está silenciado. Formas por distancia
/// con medio píxel de suavizado, para que se lea bien también a 16 px.
fn with_mic_badge(icon: &Image<'_>, muted: bool) -> Image<'static> {
    let (width, height) = (icon.width(), icon.height());
    let mut rgba = icon.rgba().to_vec();
    let size = width.min(height) as f32;
    let r = size * 0.27;
    let (cx, cy) = (
        width as f32 - r - size * 0.016,
        height as f32 - r - size * 0.016,
    );
    let ring = r * 0.22;
    let fill = if muted { BADGE_RED } else { BADGE_GREEN };
    // El micrófono: cápsula, arco abajo y pie.
    let g = r * 0.8;
    let (w, h) = (g * 0.55, g * 0.95);
    let gy = cy + r * 0.05;
    let capsule = (
        (cx, gy - h * 0.75 + w / 2.0),
        (cx, gy + h * 0.15 - w / 2.0),
        w / 2.0,
    );
    let arc_center = (cx, gy - h * 0.05);
    let arc_radius = g * 0.62;
    let stroke = (g * 0.14).max(1.0);
    let stem = ((cx, gy + h * 0.45), (cx, gy + h * 0.68));
    let slash = (
        (cx - r * 0.62, cy - r * 0.62),
        (cx + r * 0.62, cy + r * 0.62),
    );

    for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let p = (
            (i as u32 % width) as f32 + 0.5,
            (i as u32 / width) as f32 + 0.5,
        );
        let center = distance(p, (cx, cy));
        if center > r + ring + 1.0 {
            continue;
        }
        blend(pixel, BADGE_RING, coverage(center - (r + ring)));
        blend(pixel, fill, coverage(center - r));
        let mic = [
            segment_distance(p, capsule.0, capsule.1) - capsule.2,
            // Solo la mitad de abajo del arco (la "U" que sostiene la cápsula).
            if p.1 >= arc_center.1 + arc_radius * 0.34 {
                (distance(p, arc_center) - arc_radius).abs() - stroke / 2.0
            } else {
                f32::MAX
            },
            segment_distance(p, stem.0, stem.1) - stroke / 2.0,
        ]
        .into_iter()
        .fold(f32::MAX, f32::min);
        blend(pixel, BADGE_WHITE, coverage(mic));
        if muted {
            let line = segment_distance(p, slash.0, slash.1) - r * 0.1;
            // Borde rojo alrededor de la raya para separarla del micrófono.
            blend(pixel, fill, coverage(line - r * 0.12));
            blend(pixel, BADGE_WHITE, coverage(line));
        }
    }
    Image::new_owned(rgba, width, height)
}

fn distance(a: (f32, f32), b: (f32, f32)) -> f32 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

/// Distancia de `p` al segmento `a`-`b`.
fn segment_distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    distance(p, (a.0 + t * dx, a.1 + t * dy))
}

/// Cuánto cubre una forma el píxel, según su distancia firmada (negativa = dentro).
fn coverage(signed: f32) -> f32 {
    (0.5 - signed).clamp(0.0, 1.0)
}

/// Pinta `color` opaco encima del píxel con esa cobertura.
fn blend(pixel: &mut [u8; 4], color: [f32; 3], amount: f32) {
    if amount <= 0.0 {
        return;
    }
    let alpha = f32::from(pixel[3]) / 255.0;
    for (channel, target) in pixel.iter_mut().take(3).zip(color) {
        // Sobre transparente, el color del fondo no cuenta.
        let under = f32::from(*channel) * alpha;
        let mixed = target * amount + under * (1.0 - amount);
        let out_alpha = amount + alpha * (1.0 - amount);
        *channel = (mixed / out_alpha.max(f32::EPSILON))
            .round()
            .clamp(0.0, 255.0) as u8;
    }
    let out_alpha = amount + alpha * (1.0 - amount);
    pixel[3] = (out_alpha * 255.0).round().clamp(0.0, 255.0) as u8;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insignia_del_micro_segun_su_estado() {
        let base = serde_json::json!({"defaultDeviceId": "x", "muted": false, "apps": []});
        assert_eq!(MicBadge::from_mic(&base), MicBadge::None);
        let used = serde_json::json!({"defaultDeviceId": "x", "muted": false, "apps": [{"exe": "discord.exe"}]});
        assert_eq!(MicBadge::from_mic(&used), MicBadge::InUse);
        let muted = serde_json::json!({"defaultDeviceId": "x", "muted": true, "apps": [{"exe": "discord.exe"}]});
        assert_eq!(MicBadge::from_mic(&muted), MicBadge::Muted);
        let none = serde_json::json!({"defaultDeviceId": null, "muted": true, "apps": []});
        assert_eq!(MicBadge::from_mic(&none), MicBadge::None);
    }

    #[test]
    fn la_insignia_pinta_solo_la_esquina() {
        let icon = Image::new_owned(vec![0; 32 * 32 * 4], 32, 32);
        let badge = with_mic_badge(&icon, true);
        let px = |x: u32, y: u32| {
            let i = ((y * 32 + x) * 4) as usize;
            badge.rgba()[i..i + 4].to_vec()
        };
        assert_eq!(
            px(2, 2),
            vec![0, 0, 0, 0],
            "la esquina de arriba queda igual"
        );
        assert!(
            px(31, 20)[3] > 0 || px(25, 25)[3] > 0,
            "abajo a la derecha hay insignia"
        );
    }
}
