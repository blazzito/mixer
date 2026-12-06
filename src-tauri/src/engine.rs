//! Motor de canales.
//!
//! Corre en su propio hilo ("audio-engine"), inicializado en MTA, y es el único
//! dueño del estado y de los objetos COM. Recibe por un canal `mpsc`:
//! - peticiones de la interfaz (comandos de Tauri), que responde al momento;
//! - avisos de Windows (dispositivos y sesiones), que agrupa y procesa juntos.
//!
//! Con la ventana oculta duerme en `recv()` hasta el siguiente aviso: CPU ~0 %.
//! Solo con los medidores activos despierta ~30 veces por segundo.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};

use crate::audio::ComThread;
use crate::audio::devices::{DeviceEnumerator, DeviceInfo, DeviceWatch};
use crate::audio::notify::{AudioEvent, EventSink};
use crate::audio::policy::AudioPolicy;
use crate::audio::sessions::{AudioSession, DeviceSessions, SessionWatch};
use crate::audio::{icons, process};
use crate::encode;
use crate::logs;
use crate::state::{
    self, CURRENT_VERSION, Channel, ChannelPatch, Config, ConfigError, ConfigStore, Loaded, Master,
    Settings, WindowState,
};

/// Espera tras el último cambio antes de guardar (agrupa los arrastres de slider).
const SAVE_DELAY: Duration = Duration::from_millis(500);
/// ~30 lecturas de nivel por segundo.
const LEVELS_INTERVAL: Duration = Duration::from_millis(33);
/// Si guardar falla (p. ej. el archivo está bloqueado), se reintenta tras esto.
const SAVE_RETRY: Duration = Duration::from_secs(5);
/// Con la ventana visible, cada cuánto se revisa si las apps siguen abiertas.
const LIVENESS_INTERVAL: Duration = Duration::from_secs(2);
/// Límite de reaplicaciones de volumen por app ante cambios externos: si una
/// app impone su propio volumen, no se entra en un ping-pong sin fin.
const REAPPLY_LIMIT: u32 = 5;
const REAPPLY_WINDOW: Duration = Duration::from_secs(10);
/// Tiempo máximo que un comando espera la respuesta del motor.
const REPLY_TIMEOUT: Duration = Duration::from_secs(3);
/// Diferencia mínima para volver a fijar un volumen (evita escrituras inútiles).
const VOLUME_EPSILON: f32 = 0.002;
/// Procesos del sistema que no se muestran como apps.
const IGNORED_EXES: [&str; 1] = ["audiodg.exe"];
/// Tras liberar una app, durante este tiempo sus sesiones nuevas también se
/// devuelven al predeterminado y al 100 %: al cambiar de dispositivo, Windows
/// le crea una sesión nueva con el volumen que recordaba (p. ej. el 30 % del canal).
const RELEASE_GRACE: Duration = Duration::from_secs(10);
/// Aviso si Windows no deja devolver las apps a su salida predeterminada.
const RESET_ROUTES_FAILED: &str = "No se pudo devolver todas las apps al dispositivo predeterminado de Windows. Puedes hacerlo desde Configuración > Sonido > Mezclador de volumen.";

/// Nombres de los eventos que recibe la interfaz.
pub mod events {
    pub const SESSIONS_CHANGED: &str = "sessions-changed";
    pub const DEVICES_CHANGED: &str = "devices-changed";
    pub const LEVELS: &str = "levels";
    /// Cambió el Maestro (también desde la bandeja). Payload: `Master`.
    pub const MASTER_CHANGED: &str = "master-changed";
}

/// Hacia dónde manda el motor los eventos (en la app, la ventana de Tauri).
pub trait UiSink: Send + 'static {
    fn emit(&self, event: &str, payload: Value);
}

/// Peticiones de la interfaz.
#[derive(Debug)]
pub enum Request {
    GetState,
    SetMaster {
        volume: f32,
        muted: bool,
    },
    SetChannelVolume {
        id: String,
        volume: f32,
    },
    SetChannelMute {
        id: String,
        muted: bool,
    },
    SetChannelDevice {
        id: String,
        device_id: Option<String>,
    },
    AssignApp {
        exe: String,
        channel_id: Option<String>,
    },
    CreateChannel {
        name: String,
        icon: String,
        color: String,
    },
    UpdateChannel {
        id: String,
        patch: ChannelPatch,
    },
    DeleteChannel {
        id: String,
    },
    ReorderChannels {
        ids: Vec<String>,
    },
    SetLevelsEnabled {
        enabled: bool,
    },
    /// Ícono de una app como `data:image/png;base64,...` (o `null`).
    GetAppIcon {
        exe: String,
    },
    /// Desde la bandeja: silenciar o no el Maestro sin tocar su volumen.
    SetMasterMuted {
        muted: bool,
    },
    SetSettings {
        settings: Settings,
    },
    /// Todas las apps al predeterminado de Windows y al 100 %, y sin asignar.
    /// Devuelve el estado nuevo.
    ResetAudio,
    /// La ventana se movió o cambió de tamaño (se guarda con el resto).
    SetWindowState {
        state: WindowState,
    },
    GetWindowState,
    /// Guarda ya la config pendiente (antes de que el actualizador cierre Mixer).
    SaveNow,
    /// Las novedades de esta versión ya se vieron.
    DismissUpdateNotes,
}

pub type Reply = Result<Value, String>;

enum Msg {
    Request(Request, Sender<Reply>),
    Audio(AudioEvent),
    Shutdown,
}

// ---------------------------------------------------------------------------
// Handle que guarda Tauri (Send + Sync)
// ---------------------------------------------------------------------------

pub struct EngineHandle {
    tx: Sender<Msg>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl EngineHandle {
    /// Arranca el hilo del motor.
    pub fn spawn<U: UiSink>(store: ConfigStore, ui: U) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let callbacks_tx = tx.clone();
        let thread = thread::Builder::new()
            .name("audio-engine".into())
            .spawn(move || engine_thread(rx, callbacks_tx, store, ui))?;
        Ok(Self {
            tx,
            thread: Mutex::new(Some(thread)),
        })
    }

    /// Copia ligera para enviar peticiones desde otro hilo (p. ej. `spawn_blocking`).
    pub fn requester(&self) -> Requester {
        Requester(self.tx.clone())
    }

    /// Envía una petición sin esperar respuesta (para el hilo de la ventana,
    /// que no debe bloquearse).
    pub fn post(&self, request: Request) {
        let (reply_tx, _) = mpsc::channel();
        let _ = self.tx.send(Msg::Request(request, reply_tx));
    }

    /// Pide al motor que guarde y termine, y espera a que lo haga.
    pub fn shutdown(&self) {
        let _ = self.tx.send(Msg::Shutdown);
        let handle = self
            .thread
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }
}

/// Envía peticiones al motor y espera la respuesta. Bloquea: úsese fuera de
/// los hilos de la ventana y del runtime async.
#[derive(Clone)]
pub struct Requester(Sender<Msg>);

impl Requester {
    pub fn request(&self, request: Request) -> Reply {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.0
            .send(Msg::Request(request, reply_tx))
            .map_err(|_| "El motor de audio no está disponible.".to_string())?;
        reply_rx
            .recv_timeout(REPLY_TIMEOUT)
            .map_err(|_| "El motor de audio no respondió.".to_string())?
    }
}

fn engine_thread<U: UiSink>(
    rx: Receiver<Msg>,
    callbacks_tx: Sender<Msg>,
    store: ConfigStore,
    ui: U,
) {
    // Los callbacks de Windows solo hacen esto: encolar un mensaje.
    let sink: EventSink = Arc::new(move |event| {
        let _ = callbacks_tx.send(Msg::Audio(event));
    });

    let com = match ComThread::init() {
        Ok(com) => com,
        Err(e) => {
            logs::error(&format!(
                "No se pudo inicializar COM en el hilo de audio: {e}"
            ));
            return serve_unavailable(&rx);
        }
    };

    let loaded = store.load();
    if let Some(warning) = &loaded.warning {
        logs::warn(warning);
    }
    match Engine::new(&com, store, loaded, sink, ui) {
        Ok(mut engine) => engine.run(&rx),
        Err(e) => {
            logs::error(&format!("No se pudo abrir el audio de Windows: {e}"));
            serve_unavailable(&rx);
        }
    }
    // `engine` ya se soltó (con todos sus objetos COM) antes que `com`.
    drop(com);
}

/// Si el audio no arrancó, responde con error a todo hasta el cierre.
fn serve_unavailable(rx: &Receiver<Msg>) {
    while let Ok(msg) = rx.recv() {
        match msg {
            Msg::Request(_, reply) => {
                let _ = reply.send(Err("El audio de Windows no está disponible.".into()));
            }
            Msg::Audio(_) => {}
            Msg::Shutdown => return,
        }
    }
}

// ---------------------------------------------------------------------------
// Vistas que se mandan a la interfaz
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppView {
    pub exe: String,
    /// Nombre legible (descripción del .exe o el exe sin extensión).
    pub name: String,
    pub channel_id: Option<String>,
    /// Tiene al menos una sesión de audio abierta.
    pub running: bool,
    /// Está sonando ahora mismo.
    pub active: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ChannelView<'a> {
    #[serde(flatten)]
    channel: &'a Channel,
    /// `false` si tiene un dispositivo guardado que no está conectado.
    connected: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct StateView<'a> {
    master: &'a Master,
    channels: Vec<ChannelView<'a>>,
    devices: &'a [DeviceInfo],
    default_device_id: Option<&'a str>,
    apps: &'a [AppView],
    settings: &'a Settings,
    /// Novedades de esta versión si se abre por primera vez tras actualizar.
    update_notes: Option<NotesView>,
    /// `false` si Windows no deja cambiar la salida por app (solo volúmenes).
    policy_available: bool,
    warnings: &'a [String],
}

#[derive(Debug, Serialize)]
struct NotesView {
    version: &'static str,
    notes: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DevicesView<'a> {
    devices: &'a [DeviceInfo],
    default_device_id: Option<&'a str>,
}

// ---------------------------------------------------------------------------
// Motor
// ---------------------------------------------------------------------------

/// Lo que se sabe del archivo de una app. Se lee una vez por exe.
struct AppMeta {
    /// Ruta del .exe, si se pudo leer de un proceso vivo.
    path: Option<String>,
    name: String,
    /// `None` = aún no se pidió; `Some(None)` = no tiene ícono legible.
    icon: Option<Option<String>>,
}

struct Tracked<'com> {
    session: AudioSession<'com>,
    _watch: Option<SessionWatch<'com>>,
}

/// Qué hay que volver a consultar tras un lote de mensajes.
#[derive(Default)]
struct Pending {
    devices: bool,
    sessions: bool,
    external_volume: bool,
}

struct Engine<'com, U: UiSink> {
    ui: U,
    store: ConfigStore,
    config: Config,
    warnings: Vec<String>,
    sink: EventSink,
    devices: DeviceEnumerator<'com>,
    _device_watch: Option<DeviceWatch<'com>>,
    policy: Option<AudioPolicy<'com>>,
    outputs: Vec<DeviceInfo>,
    default_output: Option<String>,
    hubs: Vec<DeviceSessions<'com>>,
    /// Sesiones vivas por id de instancia.
    sessions: HashMap<String, Tracked<'com>>,
    apps: Vec<AppView>,
    app_meta: HashMap<String, AppMeta>,
    levels_enabled: bool,
    last_levels: Instant,
    dirty_since: Option<Instant>,
    /// Apps liberadas hace poco (ver `RELEASE_GRACE`).
    released: HashMap<String, Instant>,
    /// Reaplicaciones recientes por app ante cambios externos (ver `REAPPLY_LIMIT`).
    reapplied: HashMap<String, (Instant, u32)>,
    last_liveness: Instant,
}

impl<'com, U: UiSink> Engine<'com, U> {
    fn new(
        com: &'com ComThread,
        store: ConfigStore,
        loaded: Loaded,
        sink: EventSink,
        ui: U,
    ) -> Result<Self, String> {
        let devices = DeviceEnumerator::new(com).map_err(|e| e.to_string())?;
        let mut warnings: Vec<String> = loaded.warning.into_iter().collect();

        let device_watch = devices
            .watch(sink.clone())
            .map_err(|e| logs::warn(&format!("Sin avisos de dispositivos: {e}")))
            .ok();

        let policy = match AudioPolicy::new(com) {
            Ok(policy) => Some(policy),
            Err(e) => {
                logs::warn(&e.to_string());
                warnings.push(
                    "Windows no permite cambiar la salida por aplicación en este equipo. Los volúmenes sí funcionan."
                        .into(),
                );
                None
            }
        };

        let mut engine = Self {
            ui,
            store,
            config: loaded.config,
            warnings,
            sink,
            devices,
            _device_watch: device_watch,
            policy,
            outputs: Vec::new(),
            default_output: None,
            hubs: Vec::new(),
            sessions: HashMap::new(),
            apps: Vec::new(),
            app_meta: HashMap::new(),
            levels_enabled: false,
            last_levels: Instant::now(),
            dirty_since: None,
            released: HashMap::new(),
            reapplied: HashMap::new(),
            last_liveness: Instant::now(),
        };
        engine.refresh_devices();
        engine.refresh_sessions();
        engine.apply_all();
        engine.update_apps();
        Ok(engine)
    }

    // --- Bucle ---------------------------------------------------------------

    fn run(&mut self, rx: &Receiver<Msg>) {
        let mut running = true;
        while running {
            let first = match self.next_timeout() {
                None => match rx.recv() {
                    Ok(msg) => Some(msg),
                    Err(_) => break,
                },
                Some(timeout) => match rx.recv_timeout(timeout) {
                    Ok(msg) => Some(msg),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                },
            };

            // Atender este mensaje y todos los que ya esperan, y luego
            // consultar a Windows una sola vez por lote.
            let mut pending = Pending::default();
            if let Some(msg) = first {
                running = self.handle(msg, &mut pending);
                while running {
                    match rx.try_recv() {
                        Ok(msg) => running = self.handle(msg, &mut pending),
                        Err(_) => break,
                    }
                }
            }
            self.process(pending);
            self.tick();
        }
        self.save_now();
    }

    /// Devuelve `false` si hay que terminar.
    fn handle(&mut self, msg: Msg, pending: &mut Pending) -> bool {
        match msg {
            Msg::Request(request, reply) => {
                // Primero los avisos que llegaron antes: así la petición ve el
                // estado actual (p. ej. una sesión que acaba de aparecer).
                self.process(std::mem::take(pending));
                let result = self.handle_request(request).map_err(|e| e.to_string());
                let _ = reply.send(result);
            }
            Msg::Audio(AudioEvent::DevicesChanged) => pending.devices = true,
            Msg::Audio(AudioEvent::SessionsChanged) => pending.sessions = true,
            Msg::Audio(AudioEvent::ExternalVolumeChange) => pending.external_volume = true,
            Msg::Shutdown => return false,
        }
        true
    }

    fn process(&mut self, pending: Pending) {
        if pending.devices {
            self.refresh_devices();
        }
        if pending.devices || pending.sessions {
            let new_exes = self.refresh_sessions();
            if pending.devices {
                // Un dispositivo pudo volver: reaplicar todas las salidas.
                self.apply_all();
            } else {
                for exe in &new_exes {
                    self.apply_exe(exe);
                }
            }
            self.released.retain(|_, at| at.elapsed() < RELEASE_GRACE);
            for exe in &new_exes {
                if self.config.assignments.contains_key(exe) {
                    continue;
                }
                let recently = self.released.contains_key(exe);
                let pending_release = self.config.pending_release.remove(exe);
                if recently || pending_release {
                    self.route(exe, None);
                    self.set_exe_volume(exe, 1.0);
                }
                if pending_release {
                    self.mark_dirty();
                }
            }
            self.update_apps();
        }
        if pending.external_volume {
            // La app manda: se reaplica el volumen calculado, con un límite.
            self.reapply_external_volumes();
        }
    }

    /// Reaplica el volumen de las apps asignadas que alguien cambió desde
    /// fuera. Si una app lo cambia una y otra vez (impone su propio volumen),
    /// tras `REAPPLY_LIMIT` intentos en `REAPPLY_WINDOW` se le deja en paz.
    fn reapply_external_volumes(&mut self) {
        let now = Instant::now();
        self.reapplied
            .retain(|_, (since, _)| now.duration_since(*since) < REAPPLY_WINDOW);
        let targets: Vec<(String, f32)> = self
            .config
            .assignments
            .iter()
            .filter_map(|(exe, id)| Some((exe.clone(), self.config.effective_volume(id)?)))
            .collect();
        for (exe, volume) in targets {
            let drifted = self.sessions_of(&exe).any(|s| {
                s.volume()
                    .is_ok_and(|v| (v - volume).abs() >= VOLUME_EPSILON)
            });
            if !drifted {
                continue;
            }
            let entry = self.reapplied.entry(exe.clone()).or_insert((now, 0));
            entry.1 += 1;
            if entry.1 > REAPPLY_LIMIT {
                if entry.1 == REAPPLY_LIMIT + 1 {
                    logs::warn(&format!(
                        "{exe} cambia su propio volumen; se deja de corregir por un momento"
                    ));
                }
                continue;
            }
            self.set_exe_volume(&exe, volume);
        }
    }

    fn next_timeout(&self) -> Option<Duration> {
        let levels = self
            .levels_enabled
            .then(|| LEVELS_INTERVAL.saturating_sub(self.last_levels.elapsed()));
        let save = self
            .dirty_since
            .map(|t| SAVE_DELAY.saturating_sub(t.elapsed()));
        match (levels, save) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    fn tick(&mut self) {
        if self.dirty_since.is_some_and(|t| t.elapsed() >= SAVE_DELAY) {
            self.save_now();
        }
        if self.levels_enabled && self.last_levels.elapsed() >= LEVELS_INTERVAL {
            self.last_levels = Instant::now();
            self.emit_levels();
        }
        // Con la ventana visible, detectar apps que se cerraron sin avisar.
        if self.levels_enabled && self.last_liveness.elapsed() >= LIVENESS_INTERVAL {
            self.last_liveness = Instant::now();
            self.process(Pending {
                sessions: true,
                ..Pending::default()
            });
        }
    }

    // --- Peticiones ------------------------------------------------------------

    fn handle_request(&mut self, request: Request) -> Result<Value, ConfigError> {
        match request {
            Request::GetState => return Ok(self.state_json()),
            Request::SetMaster { volume, muted } => {
                self.config.set_master(volume, muted)?;
                self.apply_volumes();
                self.emit_master();
            }
            Request::SetMasterMuted { muted } => {
                self.config.master.muted = muted;
                self.apply_volumes();
                self.emit_master();
            }
            Request::SetSettings { settings } => self.config.settings = settings,
            Request::SetWindowState { state } => {
                if !state.is_plausible() {
                    return Ok(Value::Null);
                }
                // Maximizada: se guarda solo eso y se conserva el tamaño normal,
                // para que al restaurar vuelva a él.
                // Sin tamaño normal guardado se toma el inicial de la ventana.
                let next = match (state.maximized, self.config.window) {
                    (true, Some(previous)) => WindowState {
                        maximized: true,
                        ..previous
                    },
                    (true, None) => return Ok(Value::Null),
                    _ => state,
                };
                if self.config.window == Some(next) {
                    return Ok(Value::Null);
                }
                self.config.window = Some(next);
            }
            Request::DismissUpdateNotes => {
                if self.config.last_version.as_deref() == Some(CURRENT_VERSION) {
                    return Ok(Value::Null);
                }
                self.config.last_version = Some(CURRENT_VERSION.to_owned());
            }
            Request::SaveNow => {
                self.save_now();
                return Ok(Value::Null);
            }
            Request::GetWindowState => {
                return Ok(serde_json::to_value(self.config.window).unwrap_or(Value::Null));
            }
            Request::ResetAudio => {
                self.reset_audio();
                self.mark_dirty();
                return Ok(self.state_json());
            }
            Request::SetChannelVolume { id, volume } => {
                self.config.set_channel_volume(&id, volume)?;
                self.apply_channel_volumes(&id);
            }
            Request::SetChannelMute { id, muted } => {
                self.config.set_channel_mute(&id, muted)?;
                self.apply_channel_volumes(&id);
            }
            Request::SetChannelDevice { id, device_id } => {
                if let Some(device) = &device_id
                    && !self.outputs.iter().any(|d| &d.id == device)
                {
                    return Err(ConfigError::UnknownDevice(device.clone()));
                }
                self.config.set_channel_device(&id, device_id)?;
                for exe in self.config.apps_in(&id) {
                    self.apply_exe(&exe);
                }
            }
            Request::AssignApp { exe, channel_id } => {
                let exe = state::normalize_exe(&exe)?;
                let known = self.config.assignments.contains_key(&exe)
                    || self.sessions_of(&exe).next().is_some();
                if !known {
                    return Err(ConfigError::UnknownApp(exe));
                }
                self.config.assign(&exe, channel_id.as_deref())?;
                self.released.remove(&exe);
                match channel_id {
                    Some(_) => self.apply_exe(&exe),
                    None => self.release_exe(&exe),
                }
                self.update_apps();
            }
            Request::CreateChannel { name, icon, color } => {
                let channel = self.config.create_channel(&name, &icon, &color)?;
                self.mark_dirty();
                return Ok(serde_json::to_value(channel).unwrap_or(Value::Null));
            }
            Request::UpdateChannel { id, patch } => self.config.update_channel(&id, patch)?,
            Request::DeleteChannel { id } => {
                for exe in self.config.delete_channel(&id)? {
                    self.release_exe(&exe);
                }
                self.update_apps();
            }
            Request::ReorderChannels { ids } => self.config.reorder_channels(&ids)?,
            Request::SetLevelsEnabled { enabled } => {
                // Al apagarlos, un último envío en cero: los medidores no se
                // quedan con el nivel de antes ni animando con la ventana oculta.
                if self.levels_enabled && !enabled {
                    self.emit_silence();
                }
                self.levels_enabled = enabled;
                return Ok(Value::Null);
            }
            Request::GetAppIcon { exe } => {
                let exe = state::normalize_exe(&exe)?;
                return Ok(self.app_icon(&exe).map_or(Value::Null, Value::String));
            }
        }
        self.mark_dirty();
        Ok(Value::Null)
    }

    fn emit_master(&self) {
        self.ui.emit(
            events::MASTER_CHANGED,
            serde_json::to_value(&self.config.master).unwrap_or(Value::Null),
        );
    }

    /// "Restablecer audio de Windows": se borran las salidas fijadas de todas
    /// las apps (también las que dejaron otros programas) y las apps de Mixer
    /// vuelven al 100 % y a "Sin asignar". Los canales se conservan.
    fn reset_audio(&mut self) {
        if let Some(policy) = &self.policy
            && let Err(e) = policy.clear_all()
        {
            logs::warn(&format!("No se pudo restablecer las salidas por app: {e}"));
            let warning = RESET_ROUTES_FAILED.to_owned();
            if !self.warnings.contains(&warning) {
                self.warnings.push(warning);
            }
        }
        let exes: Vec<String> = std::mem::take(&mut self.config.assignments)
            .into_keys()
            .collect();
        for exe in exes {
            self.release_exe(&exe);
        }
        // Las que ya estaban sin asignar también vuelven al 100 %.
        let others: BTreeSet<String> = self
            .sessions
            .values()
            .filter_map(|t| t.session.exe.clone())
            .collect();
        for exe in others {
            self.set_exe_volume(&exe, 1.0);
        }
        self.update_apps();
    }

    fn mark_dirty(&mut self) {
        self.dirty_since = Some(Instant::now());
    }

    fn save_now(&mut self) {
        if self.dirty_since.take().is_none() {
            return;
        }
        if let Err(e) = self.store.save(&self.config) {
            logs::error(&format!(
                "No se pudo guardar config.json (se reintentará): {e}"
            ));
            // `elapsed()` de un instante futuro es 0, así que el siguiente
            // intento llega tras SAVE_RETRY + SAVE_DELAY.
            self.dirty_since = Instant::now()
                .checked_add(SAVE_RETRY)
                .or(Some(Instant::now()));
        }
    }

    // --- Consultas a Windows -------------------------------------------------

    fn refresh_devices(&mut self) {
        match self.devices.outputs() {
            Ok(outputs) => self.outputs = outputs,
            Err(e) => logs::warn(&format!("No se pudo listar las salidas: {e}")),
        }
        self.default_output = self.devices.default_output_id().ok().flatten();

        // Reabrir los gestores de sesiones (los viejos se dan de baja al soltarse).
        self.hubs.clear();
        match self.devices.session_hubs(Some(&self.sink)) {
            Ok(hubs) => self.hubs = hubs,
            Err(e) => logs::warn(&format!("No se pudo abrir las sesiones: {e}")),
        }

        let view = DevicesView {
            devices: &self.outputs,
            default_device_id: self.default_output.as_deref(),
        };
        self.ui.emit(
            events::DEVICES_CHANGED,
            serde_json::to_value(view).unwrap_or(Value::Null),
        );
    }

    /// Vuelve a enumerar las sesiones. Devuelve los exes que tienen sesiones nuevas.
    fn refresh_sessions(&mut self) -> BTreeSet<String> {
        let mut previous = std::mem::take(&mut self.sessions);
        let mut new_exes = BTreeSet::new();
        for hub in &self.hubs {
            let Ok(list) = hub.sessions() else { continue };
            for session in list {
                if self.sessions.contains_key(&session.instance_id) {
                    continue;
                }
                // Sin exe = el proceso terminó (o es protegido): no se sigue.
                let Some(exe) = session.exe.clone() else {
                    continue;
                };
                if let Some(tracked) = previous.remove(&session.instance_id) {
                    self.sessions.insert(session.instance_id.clone(), tracked);
                    continue;
                }
                if session
                    .exe
                    .as_deref()
                    .is_some_and(|exe| IGNORED_EXES.contains(&exe))
                {
                    continue;
                }
                new_exes.insert(exe);
                let watch = session.watch(self.sink.clone()).ok();
                self.sessions.insert(
                    session.instance_id.clone(),
                    Tracked {
                        session,
                        _watch: watch,
                    },
                );
            }
        }
        // Lo que queda en `previous` ya no existe: se suelta y se da de baja.
        drop(previous);
        new_exes
    }

    fn sessions_of<'a>(
        &'a self,
        exe: &'a str,
    ) -> impl Iterator<Item = &'a AudioSession<'com>> + 'a {
        self.sessions
            .values()
            .map(|t| &t.session)
            .filter(move |s| s.exe.as_deref() == Some(exe))
    }

    // --- Aplicar a Windows ---------------------------------------------------

    /// Salida que corresponde al canal: su dispositivo si está conectado; si
    /// no, el predeterminado de Windows (`None`).
    fn desired_output(&self, channel: &Channel) -> Option<String> {
        channel
            .device_id
            .clone()
            .filter(|id| self.outputs.iter().any(|d| &d.id == id))
    }

    /// Aplica salida y volumen a todas las sesiones de una app asignada.
    fn apply_exe(&self, exe: &str) {
        let Some(channel) = self
            .config
            .assignments
            .get(exe)
            .and_then(|id| self.config.channel(id))
        else {
            return;
        };
        let target = self.desired_output(channel);
        self.route(exe, target.as_deref());
        self.set_exe_volume(exe, state::effective_volume(&self.config.master, channel));
    }

    fn apply_all(&self) {
        for exe in self.config.assignments.keys() {
            self.apply_exe(exe);
        }
    }

    /// Solo volúmenes (sin tocar salidas) de todas las apps asignadas.
    fn apply_volumes(&self) {
        for (exe, id) in &self.config.assignments {
            if let Some(volume) = self.config.effective_volume(id) {
                self.set_exe_volume(exe, volume);
            }
        }
    }

    fn apply_channel_volumes(&self, channel_id: &str) {
        let Some(volume) = self.config.effective_volume(channel_id) else {
            return;
        };
        for exe in self.config.apps_in(channel_id) {
            self.set_exe_volume(&exe, volume);
        }
    }

    /// App que vuelve a "Sin asignar": predeterminado de Windows y volumen al
    /// 100 %; a partir de aquí Mixer deja de controlar su volumen.
    fn release_exe(&mut self, exe: &str) {
        if self.sessions_of(exe).next().is_none() {
            // Cerrada: Windows recuerda su salida y volumen por ejecutable;
            // se corrigen la próxima vez que suene.
            self.config.pending_release.insert(exe.to_owned());
            return;
        }
        self.released.insert(exe.to_owned(), Instant::now());
        self.route(exe, None);
        self.set_exe_volume(exe, 1.0);
    }

    fn route(&self, exe: &str, target: Option<&str>) {
        let Some(policy) = &self.policy else { return };
        let pids: BTreeSet<u32> = self.sessions_of(exe).map(|s| s.pid).collect();
        for pid in pids {
            // Confirmar que el PID sigue siendo de esta app: si terminó y
            // Windows lo reutilizó, no se mueve otro proceso por error.
            if process::exe_name(pid).as_deref() != Some(exe) {
                continue;
            }
            // Solo se escribe si cambia: mover una app crea una sesión nueva en
            // el otro dispositivo, y así ese aviso no vuelve a mover nada.
            let current = policy.app_output(pid).ok().flatten();
            let same = match (current.as_deref(), target) {
                (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                (a, b) => a == b,
            };
            if same {
                continue;
            }
            if let Err(e) = policy.set_app_output(pid, target) {
                logs::warn(&format!("No se pudo cambiar la salida de {exe}: {e}"));
            }
        }
    }

    fn set_exe_volume(&self, exe: &str, volume: f32) {
        for session in self.sessions_of(exe) {
            let unchanged = session
                .volume()
                .is_ok_and(|v| (v - volume).abs() < VOLUME_EPSILON);
            if unchanged {
                continue;
            }
            if let Err(e) = session.set_volume(volume) {
                logs::warn(&format!("No se pudo fijar el volumen de {exe}: {e}"));
            }
        }
    }

    // --- Eventos a la interfaz -------------------------------------------------

    /// Recalcula la lista de apps y avisa a la interfaz si cambió.
    fn update_apps(&mut self) {
        // (exe, pid de una sesión viva) para resolver nombres sin tomar
        // prestado `self.sessions` a la vez que `self.app_meta`.
        let mut seen: BTreeMap<String, (u32, bool)> = BTreeMap::new();
        for tracked in self.sessions.values() {
            let Some(exe) = &tracked.session.exe else {
                continue;
            };
            let entry = seen
                .entry(exe.clone())
                .or_insert((tracked.session.pid, false));
            entry.1 |= tracked.session.is_active();
        }

        let mut apps: BTreeMap<String, AppView> = BTreeMap::new();
        for (exe, (pid, active)) in seen {
            let name = self.app_name(&exe, Some(pid));
            let channel_id = self.config.assignments.get(&exe).cloned();
            apps.insert(
                exe.clone(),
                AppView {
                    exe,
                    name,
                    channel_id,
                    running: true,
                    active,
                },
            );
        }
        // Las apps asignadas que no están abiertas también se muestran (apagadas).
        let assigned: Vec<(String, String)> = self
            .config
            .assignments
            .iter()
            .filter(|(exe, _)| !apps.contains_key(*exe))
            .map(|(exe, channel)| (exe.clone(), channel.clone()))
            .collect();
        for (exe, channel) in assigned {
            let name = self.app_name(&exe, None);
            apps.insert(
                exe.clone(),
                AppView {
                    exe,
                    name,
                    channel_id: Some(channel),
                    running: false,
                    active: false,
                },
            );
        }
        let apps: Vec<AppView> = apps.into_values().collect();
        if apps != self.apps {
            self.apps = apps;
            self.ui.emit(
                events::SESSIONS_CHANGED,
                serde_json::to_value(&self.apps).unwrap_or(Value::Null),
            );
        }
    }

    /// Nombre legible de una app. Con un `pid` vivo se lee del .exe (una vez).
    fn app_name(&mut self, exe: &str, pid: Option<u32>) -> String {
        if let Some(meta) = self.app_meta.get(exe)
            && (meta.path.is_some() || pid.is_none())
        {
            return meta.name.clone();
        }
        // La ruta solo vale si sigue siendo el mismo exe (el PID pudo reutilizarse).
        let path = pid
            .and_then(process::exe_path)
            .filter(|path| process::file_name_lower(path).as_deref() == Some(exe));
        let name = path
            .as_deref()
            .and_then(icons::display_name)
            .unwrap_or_else(|| fallback_name(exe));
        self.app_meta.insert(
            exe.to_string(),
            AppMeta {
                path,
                name: name.clone(),
                icon: None,
            },
        );
        name
    }

    /// Ícono como data URL. Se calcula la primera vez que se pide y se guarda.
    fn app_icon(&mut self, exe: &str) -> Option<String> {
        let meta = self.app_meta.get_mut(exe)?;
        if let Some(icon) = &meta.icon {
            return icon.clone();
        }
        // Sin ruta todavía (la app no ha sonado en esta sesión): no se guarda
        // el resultado, así se reintenta cuando aparezca.
        let path = meta.path.as_deref()?;
        let icon = icons::icon_png(path)
            .map(|(_, _, png)| format!("data:image/png;base64,{}", encode::base64(&png)));
        meta.icon = Some(icon.clone());
        icon
    }

    fn emit_silence(&self) {
        let channels: BTreeMap<&str, f32> = self
            .config
            .channels
            .iter()
            .map(|c| (c.id.as_str(), 0.0))
            .collect();
        self.ui.emit(
            events::LEVELS,
            json!({ "channels": channels, "unassigned": 0.0 }),
        );
    }

    /// Nivel pico por canal (máximo de sus apps) y de las apps sin asignar.
    fn emit_levels(&self) {
        let mut channels: BTreeMap<&str, f32> = self
            .config
            .channels
            .iter()
            .map(|c| (c.id.as_str(), 0.0))
            .collect();
        let mut unassigned: f32 = 0.0;
        for tracked in self.sessions.values() {
            let session = &tracked.session;
            // Windows da el pico *antes* del volumen de la sesión: se escala
            // por ese volumen (que ya incluye maestro × canal, o 0 si está en
            // silencio) para que el medidor muestre lo que de verdad suena.
            let peak = session.peak().unwrap_or(0.0) * session.volume().unwrap_or(1.0);
            let channel = session
                .exe
                .as_ref()
                .and_then(|exe| self.config.assignments.get(exe));
            match channel.and_then(|id| channels.get_mut(id.as_str())) {
                Some(level) => *level = level.max(peak),
                None => unassigned = unassigned.max(peak),
            }
        }
        self.ui.emit(
            events::LEVELS,
            json!({ "channels": channels, "unassigned": unassigned }),
        );
    }

    fn state_json(&self) -> Value {
        let channels = self
            .config
            .channels
            .iter()
            .map(|channel| ChannelView {
                channel,
                connected: channel
                    .device_id
                    .as_ref()
                    .is_none_or(|id| self.outputs.iter().any(|d| &d.id == id)),
            })
            .collect();
        let view = StateView {
            master: &self.config.master,
            channels,
            devices: &self.outputs,
            default_device_id: self.default_output.as_deref(),
            apps: &self.apps,
            settings: &self.config.settings,
            update_notes: (self.config.last_version.as_deref() != Some(CURRENT_VERSION)).then(
                || NotesView {
                    version: CURRENT_VERSION,
                    notes: crate::changelog::notes_for(CURRENT_VERSION).unwrap_or(""),
                },
            ),
            policy_available: self.policy.is_some(),
            warnings: &self.warnings,
        };
        serde_json::to_value(view).unwrap_or(Value::Null)
    }
}

/// "spotify.exe" -> "Spotify".
fn fallback_name(exe: &str) -> String {
    let stem = exe.strip_suffix(".exe").unwrap_or(exe);
    let mut chars = stem.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => exe.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::fallback_name;

    #[test]
    fn nombre_de_respaldo() {
        assert_eq!(fallback_name("spotify.exe"), "Spotify");
        assert_eq!(fallback_name("ñandú.exe"), "Ñandú");
        assert_eq!(fallback_name(".exe"), ".exe");
    }
}
