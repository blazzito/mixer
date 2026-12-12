//! Motor de canales.
//!
//! Corre en su propio hilo ("audio-engine"), inicializado en MTA, y es el único
//! dueño del estado y de los objetos COM. Recibe por un canal `mpsc`:
//! - peticiones de la interfaz (comandos de Tauri), que responde al momento;
//! - avisos de Windows (dispositivos y sesiones), que agrupa y procesa juntos.
//!
//! Con la ventana oculta duerme en `recv()` hasta el siguiente aviso: CPU ~0 %.
//! Solo con los medidores activos despierta ~30 veces por segundo, y solo con
//! la ventana enfocada tiene abierto el micrófono predeterminado (sin leer su
//! audio, ver `audio::endpoint`) para que su medidor funcione.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};

use crate::appkind;
use crate::audio::ComThread;
use crate::audio::beep;
use crate::audio::device_policy::{self, DevicePolicy};
use crate::audio::devices::{DeviceEnumerator, DeviceInfo, DeviceWatch};
use crate::audio::endpoint::{Endpoint, EndpointMeter, EndpointVolume, OpenStream};
use crate::audio::mic_hotkey::{self, Combo, HotkeyEdge};
use crate::audio::notify::{AudioEvent, EventSink};
use crate::audio::policy::AudioPolicy;
use crate::audio::sessions::{AudioSession, DeviceSessions, SessionWatch};
use crate::audio::volume_keys::{VolumeKey, VolumeKeys};
use crate::audio::{icons, process};
use crate::device_notice::{self, DeviceOsd, Snapshot};
use crate::effects::{self, Feature};
use crate::encode;
use crate::logs;
use crate::state::{
    self, CURRENT_VERSION, Channel, ChannelPatch, Config, ConfigError, ConfigStore, Loaded,
    MicHotkey, MicHotkeyMode, OsdPosition, Settings, Theme, WindowState,
};
use crate::tr;
use crate::voz;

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
/// Tras conectar o quitar un micrófono, durante este rato se vuelve a poner
/// el de la prioridad si Windows elige otro (como mucho estas veces).
const MIC_SETTLE: Duration = Duration::from_secs(5);
const MIC_SETTLE_TRIES: u32 = 3;
fn mic_policy_unavailable() -> &'static str {
    tr!(
        "Windows no permite cambiar el micrófono ni \"Escuchar este dispositivo\" en este equipo.",
        "Windows doesn't allow changing the microphone or \"Listen to this device\" on this PC.",
    )
}
fn mic_change_failed() -> &'static str {
    tr!(
        "Windows no dejó hacer el cambio en el micrófono.",
        "Windows didn't allow the microphone change.",
    )
}
fn no_mic() -> &'static str {
    tr!(
        "No hay ningún micrófono conectado.",
        "No microphone connected.",
    )
}
fn device_policy_unavailable() -> &'static str {
    tr!(
        "Windows no permite habilitar ni deshabilitar dispositivos en este equipo.",
        "Windows doesn't allow enabling or disabling devices on this PC.",
    )
}
fn device_enable_failed() -> &'static str {
    tr!(
        "Windows no dejó habilitar o deshabilitar el dispositivo.",
        "Windows didn't allow enabling or disabling the device.",
    )
}
fn voz_change_failed() -> &'static str {
    tr!(
        "No se pudo cambiar Mejorar voz.",
        "Couldn't change Enhance voice.",
    )
}
fn dial_failed() -> &'static str {
    tr!(
        "Windows no dejó que Mixer tome las teclas de volumen: el dial sigue moviendo el Maestro.",
        "Windows didn't let Mixer take the volume keys: the dial keeps moving the Master.",
    )
}
fn mic_hotkey_failed() -> &'static str {
    tr!(
        "Windows no dejó registrar ese atajo: otra app ya usa esa combinación.",
        "Windows didn't allow registering that shortcut: another app already uses that combination.",
    )
}
fn no_output() -> &'static str {
    tr!(
        "No hay ninguna salida de audio predeterminada.",
        "There is no default audio output.",
    )
}
fn master_change_failed() -> &'static str {
    tr!(
        "Windows no dejó cambiar el volumen de la salida predeterminada.",
        "Windows didn't allow changing the volume of the default output.",
    )
}
/// Aviso si Windows no deja devolver las apps a su salida predeterminada.
fn reset_routes_failed() -> &'static str {
    tr!(
        "No se pudo devolver todas las apps al dispositivo predeterminado de Windows. Puedes hacerlo desde Configuración > Sonido > Mezclador de volumen.",
        "Couldn't send every app back to the Windows default device. You can do it from Settings > Sound > Volume mixer.",
    )
}

/// Nombres de los eventos que recibe la interfaz.
pub mod events {
    pub const SESSIONS_CHANGED: &str = "sessions-changed";
    pub const DEVICES_CHANGED: &str = "devices-changed";
    pub const LEVELS: &str = "levels";
    /// Cambió el Maestro: el volumen de Windows de la salida predeterminada
    /// (desde Mixer, la bandeja, el dial o Windows). Payload: `MasterView`.
    pub const MASTER_CHANGED: &str = "master-changed";
    /// Cambió algo del micrófono (dispositivo, volumen, apps…). Payload: `MicView`.
    pub const MIC_CHANGED: &str = "mic-changed";
    /// El dial movió un canal. Payload: `{ id, volume, muted }`.
    pub const CHANNEL_CHANGED: &str = "channel-changed";
}

/// Hacia dónde manda el motor los eventos (en la app, la ventana de Tauri).
pub trait UiSink: Send + 'static {
    fn emit(&self, event: &str, payload: Value);
    /// Aviso en pantalla del atajo del micrófono (silenciado o activo). Con
    /// `hold`, se queda hasta `mic_osd_hide` (se mantiene el atajo).
    fn mic_osd(&self, _muted: bool, _position: OsdPosition, _hold: bool) {}
    /// Quita el aviso (se soltó el atajo).
    fn mic_osd_hide(&self) {}
    /// El micrófono cambió de silencio mientras se mantiene el atajo.
    fn mic_osd_held_muted(&self, _muted: bool) {}
    /// Aviso en pantalla del volumen de un canal (lo movió el dial).
    fn volume_osd(&self, _view: VolumeOsd, _position: OsdPosition) {}
    /// Aviso en pantalla: se conectó o desconectó un dispositivo.
    fn device_osd(&self, _view: DeviceOsd, _position: OsdPosition) {}
}

/// Lo que muestra el aviso de volumen. `name` es texto del usuario: la
/// interfaz lo pinta como texto; `color` ya está validado (#rrggbb).
#[derive(Debug, Clone, Serialize)]
pub struct VolumeOsd {
    pub name: String,
    pub color: String,
    pub volume: f32,
    pub muted: bool,
    pub light: bool,
}

/// Peticiones de la interfaz.
#[derive(Debug)]
pub enum Request {
    GetState,
    /// Maestro: volumen y/o silencio de Windows de la salida predeterminada
    /// (por separado, así un cambio no reescribe el otro con un valor viejo).
    SetMaster {
        volume: Option<f32>,
        muted: Option<bool>,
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
    /// Prioridad de salidas de un canal: suena la primera conectada.
    SetChannelOrder {
        id: String,
        order: Vec<String>,
    },
    /// Prioridad de micrófonos: el primero conectado es el predeterminado de
    /// Windows. Devuelve el `MicView` nuevo.
    SetMicOrder {
        order: Vec<String>,
    },
    /// Volumen de Windows del micrófono predeterminado.
    SetMicVolume {
        volume: f32,
    },
    SetMicMute {
        muted: bool,
    },
    /// Olvida un dispositivo desconectado (deja de mostrarse).
    ForgetDevice {
        device_id: String,
    },
    /// Habilita o deshabilita en Windows una salida o un micrófono.
    SetDeviceEnabled {
        device_id: String,
        enabled: bool,
    },
    /// "Escuchar este dispositivo" del micrófono predeterminado.
    SetMicListen {
        enabled: bool,
    },
    /// "Mejorar voz" del micrófono predeterminado (si está instalado).
    SetVozEnabled {
        enabled: bool,
    },
    /// Id del micrófono predeterminado, para instalarle "Mejorar voz".
    VozInstallTarget,
    /// Vuelve a mandar el estado del micrófono (tras instalar el efecto).
    EmitMic,
    /// Vuelve a mandar el estado del Maestro (la bandeja, al crearse).
    EmitMaster,
    /// Guarda un preajuste propio del ecualizador de "Mejorar voz".
    SaveVozPreset {
        name: String,
        bands: Vec<crate::voz::BandView>,
    },
    /// Preajustes propios de "Mejorar sonido".
    SaveSoundPreset {
        name: String,
        bands: Vec<crate::voz::BandView>,
    },
    DeleteSoundPreset {
        name: String,
    },
    /// Las salidas con su "Mejorar sonido" y los micrófonos con su "Mejorar
    /// voz" (Configuración > Dispositivos).
    DevicesOverview,
    /// ¿Necesitan un arreglo los efectos? (ver `effects.rs`).
    EffectsHealth,
    /// Argumentos del ayudante para arreglarlos.
    EffectsFixArgs,
    /// El usuario descartó el aviso.
    DismissEffects,
    /// Otros dispositivos con el efecto, y sus ajustes ("Copiar ajustes de…").
    EffectSources {
        feature: effects::Feature,
        device_id: String,
    },
    /// ¿Es `device_id` una salida conectada? (antes de tocar su efecto).
    CheckOutput {
        device_id: String,
    },
    DeleteVozPreset {
        name: String,
    },
    /// Canal que mueven las teclas de volumen (el dial), o ninguno.
    SetDialChannel {
        id: Option<String>,
    },
    /// Atajo de teclado del micrófono, o ninguno.
    SetMicHotkey {
        hotkey: Option<MicHotkey>,
    },
    /// La ventana ganó o perdió el foco.
    SetWindowFocused {
        focused: bool,
    },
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
        self.0.send(Msg::Request(request, reply_tx)).map_err(|_| {
            tr!(
                "El motor de audio no está disponible.",
                "The audio engine isn't available."
            )
            .to_string()
        })?;
        reply_rx.recv_timeout(REPLY_TIMEOUT).map_err(|_| {
            tr!(
                "El motor de audio no respondió.",
                "The audio engine didn't respond."
            )
            .to_string()
        })?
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
                let _ = reply.send(Err(tr!(
                    "El audio de Windows no está disponible.",
                    "Windows audio isn't available."
                )
                .into()));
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
    master: MasterView,
    channels: Vec<ChannelView<'a>>,
    devices: &'a [DeviceInfo],
    /// Salidas deshabilitadas en Windows (se pueden volver a habilitar).
    disabled_devices: &'a [DeviceInfo],
    /// Salidas recordadas que no están conectadas.
    missing_devices: Vec<&'a DeviceInfo>,
    default_device_id: Option<&'a str>,
    apps: &'a [AppView],
    settings: &'a Settings,
    /// Idioma en uso ("es" o "en"; con "Automático", ya resuelto).
    language: &'static str,
    /// Novedades de esta versión si se abre por primera vez tras actualizar.
    update_notes: Option<NotesView>,
    /// Canal que mueve el dial (las teclas de volumen), si hay uno.
    dial_channel_id: Option<&'a str>,
    /// Atajo del micrófono, si está registrado.
    mic_hotkey: Option<MicHotkey>,
    /// `false` si Windows no deja cambiar la salida por app (solo volúmenes).
    policy_available: bool,
    mic: MicView<'a>,
    /// Preajustes propios del ecualizador de "Mejorar voz".
    voz_presets: &'a [crate::voz::VozPreset],
    /// Preajustes propios del ecualizador de "Mejorar sonido".
    sound_presets: &'a [crate::voz::VozPreset],
    warnings: &'a [String],
}

/// El Maestro: volumen y silencio de Windows de la salida predeterminada.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct MasterView {
    /// `None` si no hay salida o Windows no deja leer su volumen.
    volume: Option<f32>,
    muted: bool,
}

/// Volumen de Windows de la salida predeterminada (el Maestro).
struct OutputMaster<'com> {
    id: String,
    volume: EndpointVolume<'com>,
}

/// Una app que está usando un micrófono.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MicAppView {
    pub exe: String,
    pub name: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct MicView<'a> {
    devices: &'a [DeviceInfo],
    /// Micrófonos deshabilitados en Windows.
    disabled_devices: &'a [DeviceInfo],
    /// Prioridad elegida (vacía si el usuario no ha ordenado).
    device_order: &'a [String],
    /// Micrófonos recordados que no están conectados.
    missing_devices: Vec<&'a DeviceInfo>,
    /// Micrófono predeterminado de Windows (el que maneja la columna).
    default_device_id: Option<&'a str>,
    /// `None` si no hay micrófono o Windows no deja leer su volumen.
    volume: Option<f32>,
    muted: bool,
    listen: bool,
    /// `false` si Windows no deja cambiar el micrófono ni "Escuchar".
    policy_available: bool,
    /// Por qué el medidor solo marca cuando otra app usa el micrófono.
    meter_note: Option<MeterNote>,
    apps: &'a [MicAppView],
    /// "Mejorar voz" en este micrófono; `None` sin micrófono.
    voz: Option<voz::VozView>,
}

/// Por qué Mixer no tiene el micrófono abierto para el medidor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum MeterNote {
    /// Windows lo negó (Privacidad > Micrófono).
    Privacy,
    /// No se pudo abrir (p. ej. otra app lo tiene en modo exclusivo).
    Unavailable,
    /// Es Bluetooth: abrirlo bajaría la calidad de los audífonos.
    Bluetooth,
}

#[derive(Debug, Serialize)]
struct NotesView {
    version: &'static str,
    notes: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RouteView<'a> {
    id: &'a str,
    device_id: Option<&'a str>,
    device_order: &'a [String],
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DevicesView<'a> {
    /// Salida elegida y prioridad de cada canal (cambian si un aparato
    /// vuelve con otro código).
    routes: Vec<RouteView<'a>>,
    devices: &'a [DeviceInfo],
    disabled_devices: &'a [DeviceInfo],
    missing_devices: Vec<&'a DeviceInfo>,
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
    /// Cambió el micrófono predeterminado.
    inputs: bool,
    /// Alguien cambió el volumen o silencio de la salida predeterminada.
    master: bool,
    /// Alguien cambió el volumen, silencio o "Escuchar" del micrófono.
    mic: bool,
}

/// El micrófono predeterminado abierto por Mixer.
struct Mic<'com> {
    endpoint: Endpoint<'com>,
    volume: Option<EndpointVolume<'com>>,
    meter: Option<EndpointMeter<'com>>,
    /// Sesiones de apps en este micrófono.
    sessions: Option<DeviceSessions<'com>>,
    /// Abierto (sin leer audio) solo con la ventana visible y enfocada.
    stream: Option<OpenStream<'com>>,
    listen: bool,
    bluetooth: bool,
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
    disabled_outputs: Vec<DeviceInfo>,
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
    /// El Maestro: volumen de Windows de la salida predeterminada.
    master: Option<OutputMaster<'com>>,
    device_policy: Option<DevicePolicy<'com>>,
    inputs: Vec<DeviceInfo>,
    disabled_inputs: Vec<DeviceInfo>,
    /// Cambiaron los micrófonos conectados: desde cuándo se aplica la
    /// prioridad y cuántas veces más puede corregir a Windows.
    mic_settling: Option<(Instant, u32)>,
    /// Se conectó o desconectó algo: se avisa cuando se asiente.
    device_change: Option<device_notice::Change>,
    mic: Option<Mic<'com>>,
    /// Por qué no se pudo abrir el micrófono para el medidor.
    meter_note: Option<MeterNote>,
    /// La ventana de Mixer es la activa (solo entonces se abre el micrófono).
    window_focused: bool,
    /// Sesiones activas de apps en el micrófono elegido (sin la de Mixer).
    mic_sessions: Vec<AudioSession<'com>>,
    mic_apps: Vec<MicAppView>,
    /// Atajos de las teclas de volumen: solo con un canal marcado para el dial.
    volume_keys: Option<VolumeKeys>,
    /// Atajo del micrófono registrado (hilo propio).
    mic_hotkey: Option<mic_hotkey::MicHotkey>,
    /// El atajo del micrófono está pulsado (modos de mantener).
    mic_hotkey_held: bool,
    /// Hay un aviso en pantalla que dura mientras se mantiene el atajo.
    mic_osd_held: bool,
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
                    tr!(
                        "Windows no permite cambiar la salida por aplicación en este equipo. Los volúmenes sí funcionan.",
                        "Windows doesn't allow changing the output per app on this PC. Volumes still work."
                    )
                        .into(),
                );
                None
            }
        };

        let device_policy = DevicePolicy::new(com)
            .map_err(|e| logs::warn(&format!("Sin cambio de micrófono ni \"Escuchar\": {e}")))
            .ok();

        let mut engine = Self {
            ui,
            store,
            config: {
                // El idioma elegido, antes de que nada muestre textos.
                crate::i18n::set(loaded.config.settings.language);
                loaded.config
            },
            warnings,
            sink,
            devices,
            _device_watch: device_watch,
            policy,
            outputs: Vec::new(),
            disabled_outputs: Vec::new(),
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
            master: None,
            device_policy,
            inputs: Vec::new(),
            disabled_inputs: Vec::new(),
            mic_settling: None,
            device_change: None,
            mic: None,
            meter_note: None,
            window_focused: false,
            mic_sessions: Vec::new(),
            mic_apps: Vec::new(),
            volume_keys: None,
            mic_hotkey: None,
            mic_hotkey_held: false,
            mic_osd_held: false,
        };
        engine.refresh_devices();
        engine.refresh_inputs();
        engine.refresh_sessions();
        if engine.config.fold_legacy_master() {
            // Config de una 0.1.x: su Maestro pasa a los canales (ver state.rs).
            engine.mark_dirty();
        }
        if engine.config.drop_stale_dial_channel() {
            engine.mark_dirty();
        }
        if let Err(e) = engine.sync_volume_keys() {
            engine.warnings.push(e.to_string());
        }
        // Antes de descartar un atajo no válido, que se llevaría su posición.
        if engine.config.fold_legacy_osd() {
            // Config de la 0.3.0: la posición del aviso pasa a la opción general.
            engine.mark_dirty();
        }
        if engine.config.drop_invalid_mic_hotkey() {
            engine.mark_dirty();
        }
        if engine.config.seed_auto_kinds() {
            // Config de antes de la 0.6: los canales de ejemplo reciben sus tipos.
            engine.mark_dirty();
        }
        // Las apps que ya suenan al abrir Mixer, como si fueran nuevas.
        let running: Vec<String> = engine
            .sessions
            .values()
            .filter_map(|t| t.session.exe.clone())
            .collect();
        for exe in running {
            engine.auto_assign(&exe);
        }
        if let Err(e) = engine.sync_mic_hotkey() {
            engine.warnings.push(e.to_string());
        }
        // La prioridad de micrófonos pudo cambiar con Mixer cerrado.
        let _ = engine.prefer_mic();
        engine.enforce_push_to_talk();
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
        // "Pulsar para hablar" mantiene el micrófono silenciado: al salir (o
        // al reiniciarse para actualizar) se devuelve a las demás apps.
        if self.push_to_talk() {
            let _ = self.with_mic_volume(|v| v.set_muted(false));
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
            Msg::Audio(AudioEvent::InputsChanged) => pending.inputs = true,
            Msg::Audio(AudioEvent::OutputVolumeChanged) => pending.master = true,
            Msg::Audio(AudioEvent::MicChanged) => pending.mic = true,
            // Al momento, no por lotes: cada paso del dial cuenta.
            Msg::Audio(AudioEvent::VolumeKey(key)) => self.volume_key(key),
            Msg::Audio(AudioEvent::MicHotkey(edge)) => self.mic_hotkey_edge(edge),
            Msg::Shutdown => return false,
        }
        true
    }

    /// ¿Está el dispositivo en las listas que muestra Mixer (conectado,
    /// deshabilitado o recordado)?
    fn is_listed(&self, id: &str, input: bool) -> bool {
        let (active, off, known) = if input {
            (
                &self.inputs,
                &self.disabled_inputs,
                &self.config.known_inputs,
            )
        } else {
            (
                &self.outputs,
                &self.disabled_outputs,
                &self.config.known_outputs,
            )
        };
        state::is_plausible_device_id(id)
            && [active, off, known]
                .into_iter()
                .flatten()
                .any(|d| d.id.eq_ignore_ascii_case(id))
    }

    /// Pone de predeterminado en Windows el primer micrófono conectado de la
    /// prioridad (si el usuario la tiene y no lo es ya).
    fn prefer_mic(&mut self) -> Result<(), ConfigError> {
        let wanted = self.config.input_order.iter().find_map(|id| {
            self.inputs
                .iter()
                .find(|d| d.id.eq_ignore_ascii_case(id))
                .map(|d| d.id.clone())
        });
        let (Some(wanted), Some(policy)) = (wanted, &self.device_policy) else {
            return Ok(());
        };
        let console = self.devices.default_input_id().ok().flatten();
        if console
            .as_deref()
            .is_some_and(|id| id.eq_ignore_ascii_case(&wanted))
        {
            return Ok(());
        }
        // El de comunicaciones solo se cambia si era el mismo que el
        // predeterminado: si el usuario eligió otro para llamadas, se respeta.
        let communications = self
            .devices
            .default_communications_input_id()
            .ok()
            .flatten();
        let result = policy.set_default(&wanted, console == communications);
        self.refresh_inputs();
        result.map_err(|e| {
            logs::warn(&format!("No se pudo cambiar el micrófono: {e}"));
            ConfigError::Audio(mic_change_failed())
        })
    }

    fn effects_health(&self) -> effects::Health {
        effects::check(&self.outputs, &self.inputs, &self.config.replaced_devices)
    }

    /// Los demás dispositivos (también los recordados, sin conectar) que
    /// tienen ese efecto puesto, con sus ajustes.
    fn effect_sources(&self, feature: Feature, except: &str) -> Vec<Value> {
        let (active, known) = match feature {
            Feature::Voice => (&self.inputs, &self.config.known_inputs),
            Feature::Sound => (&self.outputs, &self.config.known_outputs),
        };
        let mut seen = BTreeSet::from([except.to_lowercase()]);
        active
            .iter()
            .chain(known)
            .filter(|d| seen.insert(d.id.to_lowercase()))
            .filter_map(|d| {
                let settings = match feature {
                    Feature::Voice => json!(voz::settings(&d.id).ok()?),
                    Feature::Sound => json!(crate::sound::settings(&d.id).ok()?),
                };
                Some(json!({ "id": d.id, "name": d.name, "settings": settings }))
            })
            .collect()
    }

    /// Dispositivos conectados y por dónde suena todo, ahora.
    fn device_snapshot(&self) -> Snapshot {
        let default = self.default_output.clone();
        let routes = std::iter::once((String::new(), default.clone()))
            .chain(self.config.channels.iter().map(|c| {
                let output = self.desired_output(c).or_else(|| default.clone());
                (c.id.clone(), output)
            }))
            .collect();
        Snapshot {
            outputs: self.outputs.clone(),
            inputs: self.inputs.clone(),
            disabled: self
                .disabled_outputs
                .iter()
                .chain(&self.disabled_inputs)
                .map(|d| d.id.clone())
                .collect(),
            routes,
            mic: self.mic.as_ref().map(|m| m.endpoint.id.clone()),
        }
    }

    /// Tras consultar a Windows: si cambiaron los conectados, se avisará
    /// cuando pase un momento sin más cambios.
    fn note_device_change(&mut self, before: Snapshot) {
        if before.same_devices(&self.device_snapshot()) {
            return;
        }
        let now = Instant::now();
        let due = now + device_notice::SETTLE;
        match &mut self.device_change {
            Some(change) => change.due = due,
            None => {
                self.device_change = Some(device_notice::Change {
                    before,
                    since: now,
                    due,
                });
            }
        }
    }

    fn device_change_settled(&mut self) {
        let now = Instant::now();
        if self.device_change.as_ref().is_none_or(|c| now < c.due) {
            return;
        }
        let Some(mut change) = self.device_change.take() else {
            return;
        };
        let current = self.device_snapshot();
        if current.is_empty() && change.since.elapsed() < device_notice::RESTART_GRACE {
            // Probablemente se reinicia el audio de Windows: se espera.
            change.due = now + device_notice::SETTLE;
            self.device_change = Some(change);
            return;
        }
        let osd = self.config.settings.osd;
        let light = self.config.settings.theme == Theme::Light;
        if osd.devices
            && let Some(view) = device_notice::compare(&change.before, &current, light)
        {
            self.ui.device_osd(view, osd.position);
        }
    }

    fn process(&mut self, pending: Pending) {
        let before = (pending.devices || pending.inputs).then(|| self.device_snapshot());
        self.process_batch(pending);
        if let Some(before) = before {
            self.note_device_change(before);
        }
    }

    fn process_batch(&mut self, pending: Pending) {
        if pending.devices {
            self.refresh_devices();
            self.emit_master();
        } else if pending.master {
            // El dial, el teclado o Windows movieron el volumen de la salida.
            self.emit_master();
        }
        if pending.devices || pending.inputs {
            let ids = |list: &[DeviceInfo]| list.iter().map(|d| d.id.clone()).collect::<Vec<_>>();
            let before = ids(&self.inputs);
            self.refresh_inputs();
            if ids(&self.inputs) != before {
                // Se conectó o se quitó uno: manda la prioridad. Windows puede
                // elegir otro por su cuenta un momento después, así que se
                // insiste un poco; pasado ese rato, se respeta lo que haya.
                self.mic_settling = Some((Instant::now(), MIC_SETTLE_TRIES));
            }
            if let Some((since, tries)) = self.mic_settling {
                if tries == 0 || since.elapsed() > MIC_SETTLE {
                    self.mic_settling = None;
                } else {
                    let default = self.mic.as_ref().map(|m| m.endpoint.id.clone());
                    let _ = self.prefer_mic();
                    if self.mic.as_ref().map(|m| m.endpoint.id.clone()) != default {
                        self.mic_settling = Some((since, tries - 1));
                    }
                }
            }
            self.emit_mic();
        } else if pending.mic {
            // Si la lectura falla, se queda el valor que había.
            if let Some(mic) = &mut self.mic
                && let Ok(listen) = device_policy::listen(&mic.endpoint)
            {
                mic.listen = listen;
            }
            self.emit_mic();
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
                if !recently && !pending_release {
                    self.auto_assign(exe);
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
        // Con la ventana oculta, la bandeja sigue mostrando si alguna app usa
        // el micrófono: se mira cada `LIVENESS_INTERVAL`.
        let mic = (!self.levels_enabled && self.mic.is_some())
            .then(|| LIVENESS_INTERVAL.saturating_sub(self.last_liveness.elapsed()));
        let notice = self
            .device_change
            .as_ref()
            .map(|c| c.due.saturating_duration_since(Instant::now()));
        [levels, save, mic, notice].into_iter().flatten().min()
    }

    fn tick(&mut self) {
        self.device_change_settled();
        if self.dirty_since.is_some_and(|t| t.elapsed() >= SAVE_DELAY) {
            self.save_now();
        }
        if self.levels_enabled && self.last_levels.elapsed() >= LEVELS_INTERVAL {
            self.last_levels = Instant::now();
            self.emit_levels();
        }
        // Con la ventana visible, detectar apps que se cerraron sin avisar
        // y las que empezaron o dejaron de usar el micrófono.
        if self.levels_enabled && self.last_liveness.elapsed() >= LIVENESS_INTERVAL {
            self.last_liveness = Instant::now();
            self.process(Pending {
                sessions: true,
                ..Pending::default()
            });
            self.check_mic_stream();
            if self
                .master
                .as_ref()
                .is_some_and(|m| m.volume.level().is_err())
            {
                logs::warn("La salida predeterminada dejó de responder; se vuelve a abrir");
                self.master = None;
                self.master = self
                    .default_output
                    .clone()
                    .and_then(|id| self.open_master(id));
                self.emit_master();
            }
            if self.refresh_mic_apps() {
                self.emit_mic();
            }
        } else if !self.levels_enabled
            && self.mic.is_some()
            && self.last_liveness.elapsed() >= LIVENESS_INTERVAL
        {
            // Oculta: solo las sesiones del micrófono, para la bandeja.
            self.last_liveness = Instant::now();
            if self.refresh_mic_apps() {
                self.emit_mic();
            }
        }
    }

    // --- Peticiones ------------------------------------------------------------

    fn handle_request(&mut self, request: Request) -> Result<Value, ConfigError> {
        match request {
            Request::GetState => return Ok(self.state_json()),
            Request::SetMaster { volume, muted } => {
                let volume = volume.map(state::check_volume).transpose()?;
                self.with_master(|v| {
                    if let Some(volume) = volume {
                        v.set_level(volume)?;
                    }
                    if let Some(muted) = muted {
                        v.set_muted(muted)?;
                    }
                    Ok(())
                })?;
                // Para la bandeja (la interfaz ya lo muestra).
                self.emit_master();
                return Ok(Value::Null);
            }
            Request::SetMasterMuted { muted } => {
                self.with_master(|v| v.set_muted(muted))?;
                self.emit_master();
                return Ok(Value::Null);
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
                self.emit_channel(&id);
            }
            Request::SetChannelMute { id, muted } => {
                self.config.set_channel_mute(&id, muted)?;
                self.apply_channel_volumes(&id);
                self.emit_channel(&id);
            }
            Request::SetChannelDevice { id, device_id } => {
                if let Some(device) = &device_id
                    && !self.is_listed(device, false)
                {
                    return Err(ConfigError::UnknownDevice(device.clone()));
                }
                self.config.set_channel_device(&id, device_id)?;
                for exe in self.config.apps_in(&id) {
                    self.apply_exe(&exe);
                }
            }
            Request::SetChannelOrder { id, order } => {
                if let Some(unknown) = order.iter().find(|d| !self.is_listed(d, false)) {
                    return Err(ConfigError::UnknownDevice(unknown.clone()));
                }
                self.config.set_channel_order(&id, &order)?;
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
                self.config.note_manual_assign(&exe, channel_id.is_some());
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
            Request::UpdateChannel { id, patch } => {
                let kinds_changed = patch.auto_kinds.is_some();
                self.config.update_channel(&id, patch)?;
                if kinds_changed {
                    // Las apps que ya suenan sin asignar también van.
                    let running: Vec<String> = self
                        .sessions
                        .values()
                        .filter_map(|t| t.session.exe.clone())
                        .collect();
                    for exe in running {
                        self.auto_assign(&exe);
                    }
                    self.update_apps();
                }
            }
            Request::DeleteChannel { id } => {
                for exe in self.config.delete_channel(&id)? {
                    self.release_exe(&exe);
                }
                self.update_apps();
                // Si era el del dial, los atajos se quitan.
                let _ = self.sync_volume_keys();
            }
            Request::SetMicHotkey { hotkey } => {
                let previous = self.config.mic_hotkey;
                self.config.set_mic_hotkey(hotkey)?;
                if let Err(e) = self.sync_mic_hotkey() {
                    // Vuelve al atajo de antes (que sí estaba registrado).
                    self.config.mic_hotkey = previous;
                    let _ = self.sync_mic_hotkey();
                    return Err(e);
                }
                let was_ptt = previous.is_some_and(|h| h.mode == MicHotkeyMode::PushToTalk);
                let is_ptt = self.push_to_talk();
                if was_ptt && !is_ptt {
                    // Ya no hace falta tenerlo silenciado.
                    let _ = self.with_mic_volume(|v| v.set_muted(false));
                }
                self.enforce_push_to_talk();
                self.emit_mic();
            }
            Request::SetDialChannel { id } => {
                self.config.set_dial_channel(id)?;
                if let Err(e) = self.sync_volume_keys() {
                    self.config.dial_channel = None;
                    return Err(e);
                }
            }
            Request::ReorderChannels { ids } => self.config.reorder_channels(&ids)?,
            Request::SaveVozPreset { name, bands } => self.config.save_voz_preset(&name, &bands)?,
            Request::DeleteVozPreset { name } => self.config.delete_voz_preset(&name),
            Request::SaveSoundPreset { name, bands } => {
                self.config.save_sound_preset(&name, &bands)?;
            }
            Request::DeleteSoundPreset { name } => self.config.delete_sound_preset(&name),
            Request::DevicesOverview => {
                let outputs: Vec<Value> = self
                    .outputs
                    .iter()
                    .map(|d| {
                        json!({
                            "id": d.id,
                            "name": d.name,
                            "kind": d.kind,
                            "sound": crate::sound::view(&d.id),
                        })
                    })
                    .collect();
                let inputs: Vec<Value> = self
                    .inputs
                    .iter()
                    .map(|d| {
                        json!({
                            "id": d.id,
                            "name": d.name,
                            "kind": d.kind,
                            "voz": voz::view(&d.id).state,
                        })
                    })
                    .collect();
                return Ok(json!({ "outputs": outputs, "inputs": inputs }));
            }
            Request::EffectsHealth => {
                let health = self.effects_health();
                let dismissed = health
                    .signatures()
                    .iter()
                    .all(|s| self.config.effects_dismissed.contains(s));
                return Ok(json!({
                    "lost": health.lost,
                    "outdated": health.outdated,
                    "dismissed": dismissed,
                }));
            }
            Request::EffectsFixArgs => {
                let health = self.effects_health();
                if !health.needs_fix() {
                    return Ok(Value::Null);
                }
                // Si alguno vuelve a fallar después, se avisa otra vez.
                if !self.config.effects_dismissed.is_empty() {
                    self.config.effects_dismissed.clear();
                    self.mark_dirty();
                }
                return Ok(Value::String(health.fix_args()));
            }
            Request::DismissEffects => {
                let signatures = self.effects_health().signatures();
                self.config.dismiss_effects(signatures);
            }
            Request::EffectSources { feature, device_id } => {
                return Ok(Value::Array(self.effect_sources(feature, &device_id)));
            }
            Request::CheckOutput { device_id } => {
                let known = state::is_plausible_device_id(&device_id)
                    && self
                        .outputs
                        .iter()
                        .any(|d| d.id.eq_ignore_ascii_case(&device_id));
                if !known {
                    return Err(ConfigError::UnknownDevice(device_id));
                }
                return Ok(Value::Null);
            }
            Request::SetLevelsEnabled { enabled } => {
                // Al apagarlos, un último envío en cero: los medidores no se
                // quedan con el nivel de antes ni animando con la ventana oculta.
                if self.levels_enabled && !enabled {
                    self.emit_silence();
                }
                let showing = enabled && !self.levels_enabled;
                self.levels_enabled = enabled;
                self.sync_mic_stream();
                if showing {
                    // Puede que haya cambiado algo mientras estaba oculta.
                    self.refresh_mic_apps();
                    self.emit_mic();
                }
                return Ok(Value::Null);
            }
            Request::SetMicOrder { order } => {
                if let Some(unknown) = order.iter().find(|d| !self.is_listed(d, true)) {
                    return Err(ConfigError::UnknownDevice(unknown.clone()));
                }
                if self.device_policy.is_none() {
                    return Err(ConfigError::Audio(mic_policy_unavailable()));
                }
                self.config.set_input_order(&order)?;
                self.mark_dirty();
                let result = self.prefer_mic();
                self.emit_mic();
                result?;
                return Ok(self.mic_json());
            }
            Request::SetMicVolume { volume } => {
                let volume = state::check_volume(volume)?;
                self.with_mic_volume(|v| v.set_level(volume))?;
                return Ok(Value::Null);
            }
            Request::SetMicMute { muted } => {
                self.with_mic_volume(|v| v.set_muted(muted))?;
                return Ok(Value::Null);
            }
            Request::ForgetDevice { device_id } => {
                // Uno conectado o deshabilitado no está "desconectado": no se olvida.
                let present = |list: &[DeviceInfo]| {
                    list.iter().any(|d| d.id.eq_ignore_ascii_case(&device_id))
                };
                if !state::is_plausible_device_id(&device_id)
                    || present(&self.outputs)
                    || present(&self.inputs)
                    || present(&self.disabled_outputs)
                    || present(&self.disabled_inputs)
                    || !self.config.forget_device(&device_id)
                {
                    return Err(ConfigError::UnknownDevice(device_id));
                }
                self.mark_dirty();
                self.emit_devices();
                self.emit_mic();
                return Ok(Value::Null);
            }
            Request::SetDeviceEnabled { device_id, enabled } => {
                // Solo dispositivos que Mixer muestra: deshabilitar uno activo
                // o habilitar uno deshabilitado.
                let (now, other) = if enabled {
                    (&self.disabled_outputs, &self.disabled_inputs)
                } else {
                    (&self.outputs, &self.inputs)
                };
                let known = |list: &[DeviceInfo]| {
                    list.iter().any(|d| d.id.eq_ignore_ascii_case(&device_id))
                };
                if !state::is_plausible_device_id(&device_id) || !(known(now) || known(other)) {
                    return Err(ConfigError::UnknownDevice(device_id));
                }
                let policy = self
                    .device_policy
                    .as_ref()
                    .ok_or(ConfigError::Audio(device_policy_unavailable()))?;
                let result = policy.set_enabled(&device_id, enabled);
                // Windows también avisa (OnDeviceStateChanged), pero así la
                // lista cambia ya, sin esperar al siguiente lote.
                self.refresh_devices();
                self.refresh_inputs();
                self.emit_mic();
                result.map_err(|e| {
                    logs::warn(&format!(
                        "No se pudo habilitar/deshabilitar {device_id}: {e}"
                    ));
                    ConfigError::Audio(device_enable_failed())
                })?;
                return Ok(Value::Null);
            }
            Request::SetMicListen { enabled } => {
                let policy = self
                    .device_policy
                    .as_ref()
                    .ok_or(ConfigError::Audio(mic_policy_unavailable()))?;
                let mic = self.mic.as_mut().ok_or(ConfigError::Audio(no_mic()))?;
                policy.set_listen(&mic.endpoint.id, enabled).map_err(|e| {
                    logs::warn(&format!("No se pudo cambiar \"Escuchar\": {e}"));
                    ConfigError::Audio(mic_change_failed())
                })?;
                mic.listen = device_policy::listen(&mic.endpoint).unwrap_or(enabled);
                // El eco de Windows pudo emitir un valor intermedio: el último manda.
                self.emit_mic();
                return Ok(Value::Null);
            }
            Request::SetVozEnabled { enabled } => {
                let mic = self.mic.as_ref().ok_or(ConfigError::Audio(no_mic()))?;
                voz::set_enabled(&mic.endpoint.id, enabled).map_err(|e| {
                    logs::warn(&format!("Mejorar voz: {e}"));
                    ConfigError::Audio(voz_change_failed())
                })?;
                self.emit_mic();
                return Ok(Value::Null);
            }
            Request::VozInstallTarget => {
                let mic = self.mic.as_ref().ok_or(ConfigError::Audio(no_mic()))?;
                return Ok(Value::String(mic.endpoint.id.clone()));
            }
            Request::EmitMic => {
                self.emit_mic();
                return Ok(Value::Null);
            }
            Request::EmitMaster => {
                self.emit_master();
                return Ok(Value::Null);
            }
            Request::SetWindowFocused { focused } => {
                self.window_focused = focused;
                self.sync_mic_stream();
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

    /// Aplica un cambio al volumen de Windows del micrófono predeterminado.
    fn with_mic_volume(
        &self,
        change: impl FnOnce(&EndpointVolume<'com>) -> crate::audio::AudioResult<()>,
    ) -> Result<(), ConfigError> {
        let volume = self
            .mic
            .as_ref()
            .ok_or(ConfigError::Audio(no_mic()))?
            .volume
            .as_ref()
            .ok_or(ConfigError::Audio(mic_change_failed()))?;
        change(volume).map_err(|e| {
            logs::warn(&format!("No se pudo cambiar el volumen del micrófono: {e}"));
            ConfigError::Audio(mic_change_failed())
        })
    }

    /// Con un canal marcado para el dial, los atajos de las teclas de volumen
    /// registrados; sin canal, quitados (Windows las maneja como siempre).
    fn sync_volume_keys(&mut self) -> Result<(), ConfigError> {
        if self.config.dial_channel.is_none() {
            self.volume_keys = None;
            return Ok(());
        }
        if self.volume_keys.is_some() {
            return Ok(());
        }
        let sink = self.sink.clone();
        match VolumeKeys::start(Arc::new(move |key| sink(AudioEvent::VolumeKey(key)))) {
            Ok(keys) => {
                self.volume_keys = Some(keys);
                Ok(())
            }
            Err(e) => {
                logs::warn(&e);
                Err(ConfigError::Audio(dial_failed()))
            }
        }
    }

    /// Registra el atajo del micrófono de la config (o lo quita si no hay).
    /// Siempre empieza de cero: la combinación pudo cambiar.
    fn sync_mic_hotkey(&mut self) -> Result<(), ConfigError> {
        self.mic_hotkey = None;
        self.mic_hotkey_held = false;
        let Some(hotkey) = self.config.mic_hotkey else {
            return Ok(());
        };
        let combo = Combo {
            key: hotkey.key,
            ctrl: hotkey.ctrl,
            alt: hotkey.alt,
            shift: hotkey.shift,
        };
        let sink = self.sink.clone();
        match mic_hotkey::MicHotkey::start(
            combo,
            Arc::new(move |edge| sink(AudioEvent::MicHotkey(edge))),
        ) {
            Ok(registered) => {
                self.mic_hotkey = Some(registered);
                Ok(())
            }
            Err(e) => {
                logs::warn(&e);
                Err(ConfigError::Audio(mic_hotkey_failed()))
            }
        }
    }

    /// El atajo registrado está en modo "pulsar para hablar".
    fn push_to_talk(&self) -> bool {
        self.mic_hotkey.is_some()
            && self
                .config
                .mic_hotkey
                .is_some_and(|h| h.mode == MicHotkeyMode::PushToTalk)
    }

    /// En "pulsar para hablar", el micrófono está silenciado mientras no se
    /// pulse el atajo (también uno recién conectado).
    fn enforce_push_to_talk(&self) {
        if self.push_to_talk() && !self.mic_hotkey_held {
            let _ = self.with_mic_volume(|v| v.set_muted(true));
        }
    }

    /// Se pulsó o se soltó el atajo del micrófono.
    fn mic_hotkey_edge(&mut self, edge: HotkeyEdge) {
        if edge == HotkeyEdge::Released && self.mic_osd_held {
            // El aviso de mantener pulsado se va al soltar, pase lo que pase
            // después (micro desconectado, atajo cambiado o quitado mientras
            // se mantenía). El de silenciar/activar dura su tiempo.
            self.mic_osd_held = false;
            self.ui.mic_osd_hide();
        }
        let Some(hotkey) = self.config.mic_hotkey else {
            return;
        };
        self.mic_hotkey_held = edge == HotkeyEdge::Pressed;
        let pressed = self.mic_hotkey_held;
        let muted = match hotkey.mode {
            MicHotkeyMode::PushToTalk => !pressed,
            MicHotkeyMode::PushToMute => pressed,
            MicHotkeyMode::Toggle => {
                if !pressed {
                    return;
                }
                let current = self
                    .mic
                    .as_ref()
                    .and_then(|m| m.volume.as_ref())
                    .and_then(|v| v.muted().ok());
                let Some(current) = current else {
                    return;
                };
                !current
            }
        };
        if self.with_mic_volume(|v| v.set_muted(muted)).is_ok() {
            if hotkey.sound {
                beep::play(muted);
            }
            let osd = self.config.settings.osd;
            if osd.mic {
                match hotkey.mode {
                    // Mantener: el aviso dura lo que dura la pulsación.
                    MicHotkeyMode::PushToTalk | MicHotkeyMode::PushToMute if pressed => {
                        self.mic_osd_held = true;
                        self.ui.mic_osd(muted, osd.position, true);
                    }
                    // Al soltar ya se ocultó arriba.
                    MicHotkeyMode::PushToTalk | MicHotkeyMode::PushToMute => {}
                    MicHotkeyMode::Toggle => self.ui.mic_osd(muted, osd.position, false),
                }
            }
            self.emit_mic();
        }
    }

    /// Una tecla de volumen: mueve el canal del dial y lo avisa a la interfaz.
    fn volume_key(&mut self, key: VolumeKey) {
        let up = match key {
            VolumeKey::Up => Some(true),
            VolumeKey::Down => Some(false),
            VolumeKey::Mute => None,
        };
        let Some(id) = self.config.dial_step(up) else {
            return;
        };
        self.apply_channel_volumes(&id);
        self.mark_dirty();
        self.emit_channel(&id);
        let osd = self.config.settings.osd;
        if osd.volume
            && let Some(channel) = self.config.channel(&id)
        {
            self.ui.volume_osd(
                VolumeOsd {
                    name: channel.name.clone(),
                    color: channel.color.clone(),
                    volume: channel.volume,
                    muted: channel.muted,
                    light: self.config.settings.theme == Theme::Light,
                },
                osd.position,
            );
        }
    }

    /// Avisa a las ventanas (la grande y el mezclador pequeño) del volumen y
    /// silencio de un canal. Cada una ignora el campo que está cambiando ella.
    fn emit_channel(&self, id: &str) {
        if let Some(channel) = self.config.channel(id) {
            self.ui.emit(
                events::CHANNEL_CHANGED,
                json!({ "id": channel.id, "volume": channel.volume, "muted": channel.muted }),
            );
        }
    }

    /// Aplica un cambio al volumen de Windows de la salida predeterminada.
    fn with_master(
        &self,
        change: impl FnOnce(&EndpointVolume<'com>) -> crate::audio::AudioResult<()>,
    ) -> Result<(), ConfigError> {
        let master = self
            .master
            .as_ref()
            .ok_or(ConfigError::Audio(no_output()))?;
        change(&master.volume).map_err(|e| {
            logs::warn(&format!("No se pudo cambiar el volumen de la salida: {e}"));
            ConfigError::Audio(master_change_failed())
        })
    }

    fn master_view(&self) -> MasterView {
        let volume = self.master.as_ref().map(|m| &m.volume);
        MasterView {
            volume: volume.and_then(|v| v.level().ok()),
            muted: volume.is_some_and(|v| v.muted().unwrap_or(false)),
        }
    }

    fn emit_master(&self) {
        self.ui.emit(
            events::MASTER_CHANGED,
            serde_json::to_value(self.master_view()).unwrap_or(Value::Null),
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
            let warning = reset_routes_failed().to_owned();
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
        let disabled = match self.devices.disabled_outputs() {
            Ok(disabled) => {
                self.disabled_outputs = disabled;
                true
            }
            Err(e) => {
                logs::warn(&format!(
                    "No se pudo listar las salidas deshabilitadas: {e}"
                ));
                false
            }
        };
        match self.devices.outputs() {
            Ok(outputs) => {
                self.outputs = outputs;
                // Sin la lista de deshabilitados no se sabe cuáles faltan.
                if disabled {
                    let present: Vec<&DeviceInfo> =
                        self.outputs.iter().chain(&self.disabled_outputs).collect();
                    let moved = self.config.adopt_outputs(&self.outputs, &present);
                    self.note_moved(&moved);
                }
                if self.config.remember_outputs(&self.outputs) {
                    self.mark_dirty();
                }
            }
            Err(e) => logs::warn(&format!("No se pudo listar las salidas: {e}")),
        }
        match self.devices.default_output_id() {
            Ok(default) => self.default_output = default,
            // Un error pasajero no cambia el Maestro: se conserva el actual.
            Err(e) => logs::warn(&format!("No se pudo leer la salida predeterminada: {e}")),
        }
        let current = self.master.as_ref().map(|m| m.id.as_str());
        let connected =
            current.is_some_and(|id| self.outputs.iter().any(|d| d.id.eq_ignore_ascii_case(id)));
        // También si dejó de responder (p. ej. se reinició el audio de Windows).
        let dead = self
            .master
            .as_ref()
            .is_some_and(|m| m.volume.level().is_err());
        if current != self.default_output.as_deref() || !connected || dead {
            // Primero se suelta el anterior (se da de baja su aviso).
            self.master = None;
            self.master = self
                .default_output
                .clone()
                .and_then(|id| self.open_master(id));
        }

        // Reabrir los gestores de sesiones (los viejos se dan de baja al soltarse).
        self.hubs.clear();
        match self.devices.session_hubs(Some(&self.sink)) {
            Ok(hubs) => self.hubs = hubs,
            Err(e) => logs::warn(&format!("No se pudo abrir las sesiones: {e}")),
        }

        self.emit_devices();
    }

    /// Aparatos reconocidos con un código nuevo: se guarda y se anota.
    fn note_moved(&mut self, moved: &[(String, String)]) {
        for (old, new) in moved {
            logs::warn(&format!(
                "Mismo dispositivo con otro código: {old} -> {new}"
            ));
        }
        if !moved.is_empty() {
            self.mark_dirty();
        }
    }

    fn emit_devices(&self) {
        let view = DevicesView {
            devices: &self.outputs,
            disabled_devices: &self.disabled_outputs,
            missing_devices: self.missing_outputs(),
            default_device_id: self.default_output.as_deref(),
            routes: self
                .config
                .channels
                .iter()
                .map(|c| RouteView {
                    id: &c.id,
                    device_id: c.device_id.as_deref(),
                    device_order: &c.device_order,
                })
                .collect(),
        };
        self.ui.emit(
            events::DEVICES_CHANGED,
            serde_json::to_value(view).unwrap_or(Value::Null),
        );
    }

    fn missing_outputs(&self) -> Vec<&DeviceInfo> {
        missing(
            &self.config.known_outputs,
            &self.outputs,
            &self.disabled_outputs,
        )
    }

    fn missing_inputs(&self) -> Vec<&DeviceInfo> {
        missing(
            &self.config.known_inputs,
            &self.inputs,
            &self.disabled_inputs,
        )
    }

    /// Abre el volumen de Windows de la salida `id`, con aviso de cambios externos.
    fn open_master(&self, id: String) -> Option<OutputMaster<'com>> {
        let endpoint = self
            .devices
            .endpoint(&id)
            .map_err(|e| logs::warn(&format!("No se pudo abrir la salida predeterminada: {e}")))
            .ok()?;
        let volume = endpoint
            .volume(Some((&self.sink, AudioEvent::OutputVolumeChanged)))
            .map_err(|e| logs::warn(&format!("Sin volumen de la salida predeterminada: {e}")))
            .ok()?;
        Some(OutputMaster { id, volume })
    }

    /// Lista de micrófonos y el predeterminado. El micrófono abierto solo se
    /// cambia si ya no es el predeterminado o se desconectó.
    fn refresh_inputs(&mut self) {
        let disabled = match self.devices.disabled_inputs() {
            Ok(disabled) => {
                self.disabled_inputs = disabled;
                true
            }
            Err(e) => {
                logs::warn(&format!(
                    "No se pudo listar los micrófonos deshabilitados: {e}"
                ));
                false
            }
        };
        match self.devices.inputs() {
            Ok(inputs) => {
                self.inputs = inputs;
                if disabled {
                    let present: Vec<&DeviceInfo> =
                        self.inputs.iter().chain(&self.disabled_inputs).collect();
                    let moved = self.config.adopt_inputs(&self.inputs, &present);
                    self.note_moved(&moved);
                }
                if self.config.remember_inputs(&self.inputs) {
                    self.mark_dirty();
                }
            }
            Err(e) => logs::warn(&format!("No se pudo listar los micrófonos: {e}")),
        }
        let default = match self.devices.default_input_id() {
            Ok(default) => default,
            Err(e) => {
                // Un error pasajero no es "no hay micrófono": se conserva el actual.
                logs::warn(&format!("No se pudo leer el micrófono predeterminado: {e}"));
                return;
            }
        };
        let current = self.mic.as_ref().map(|m| m.endpoint.id.as_str());
        let connected =
            current.is_some_and(|id| self.inputs.iter().any(|d| d.id.eq_ignore_ascii_case(id)));
        if current != default.as_deref() || !connected {
            self.set_mic(default.as_deref());
        }
        self.refresh_mic_apps();
    }

    /// Suelta el micrófono abierto (su flujo, su aviso y sus sesiones) y abre `id`.
    fn set_mic(&mut self, id: Option<&str>) {
        self.mic_sessions.clear();
        self.mic = None;
        self.meter_note = None;
        self.mic = id.and_then(|id| self.open_mic(id));
        self.sync_mic_stream();
        // Un micrófono nuevo también empieza silenciado en "pulsar para hablar".
        self.enforce_push_to_talk();
    }

    fn open_mic(&self, id: &str) -> Option<Mic<'com>> {
        let endpoint = self
            .devices
            .endpoint(id)
            .map_err(|e| logs::warn(&format!("No se pudo abrir el micrófono: {e}")))
            .ok()?;
        let volume = endpoint
            .volume(Some((&self.sink, AudioEvent::MicChanged)))
            .map_err(|e| logs::warn(&format!("Sin volumen del micrófono: {e}")))
            .ok();
        let meter = endpoint
            .meter()
            .map_err(|e| logs::warn(&format!("Sin medidor del micrófono: {e}")))
            .ok();
        let sessions = endpoint
            .sessions()
            .map_err(|e| logs::warn(&format!("Sin sesiones del micrófono: {e}")))
            .ok();
        Some(Mic {
            listen: device_policy::listen(&endpoint).unwrap_or(false),
            bluetooth: endpoint.is_bluetooth(),
            endpoint,
            volume,
            meter,
            sessions,
            stream: None,
        })
    }

    /// El micrófono abierto (sin leer audio) solo con la ventana visible y
    /// enfocada, y nunca si es Bluetooth. Si otra app lo usa, el medidor
    /// funciona igual sin abrirlo.
    fn sync_mic_stream(&mut self) {
        let wanted = self.levels_enabled && self.window_focused;
        let Some(mic) = &mut self.mic else { return };
        if !wanted || mic.bluetooth {
            mic.stream = None;
            return;
        }
        if mic.stream.is_some() {
            return;
        }
        let note = match mic.endpoint.open_stream() {
            Ok(stream) => {
                mic.stream = Some(stream);
                None
            }
            Err(e) => {
                let note = if e.is_access_denied() {
                    MeterNote::Privacy
                } else {
                    MeterNote::Unavailable
                };
                if self.meter_note != Some(note) {
                    logs::warn(&format!(
                        "No se pudo abrir el micrófono para el medidor: {e}"
                    ));
                }
                Some(note)
            }
        };
        if self.meter_note != note {
            self.meter_note = note;
            self.emit_mic();
        }
    }

    /// Con la ventana visible: si el flujo del medidor dejó de servir, se
    /// reabre el micrófono; si no se pudo abrir, se reintenta.
    fn check_mic_stream(&mut self) {
        let dead = self
            .mic
            .as_ref()
            .and_then(|m| m.stream.as_ref())
            .is_some_and(|stream| !stream.is_alive());
        if dead {
            logs::warn("El micrófono dejó de responder; se vuelve a abrir");
            let id = self.mic.as_ref().map(|m| m.endpoint.id.clone());
            self.set_mic(id.as_deref());
            self.emit_mic();
        } else if self.meter_note.is_some() {
            self.sync_mic_stream();
        }
    }

    /// Apps que usan el micrófono elegido ahora mismo. Devuelve `true` si la
    /// lista cambió.
    fn refresh_mic_apps(&mut self) -> bool {
        let own = std::process::id();
        let sessions: Vec<AudioSession<'com>> = self
            .mic
            .as_ref()
            .and_then(|m| m.sessions.as_ref())
            .and_then(|hub| hub.sessions().ok())
            .unwrap_or_default()
            .into_iter()
            .filter(|s| {
                s.pid != own
                    && s.is_active()
                    && s.exe
                        .as_deref()
                        .is_some_and(|exe| !IGNORED_EXES.contains(&exe))
            })
            .collect();
        let mut seen = BTreeSet::new();
        let found: Vec<(String, u32)> = sessions
            .iter()
            .filter_map(|s| Some((s.exe.clone()?, s.pid)))
            .filter(|(exe, _)| seen.insert(exe.clone()))
            .collect();
        self.mic_sessions = sessions;
        let mut apps: Vec<MicAppView> = found
            .into_iter()
            .map(|(exe, pid)| MicAppView {
                name: self.app_name(&exe, Some(pid)),
                exe,
            })
            .collect();
        apps.sort_by_key(|a| a.name.to_lowercase());
        if apps == self.mic_apps {
            return false;
        }
        self.mic_apps = apps;
        true
    }

    fn mic_view(&self) -> MicView<'_> {
        let volume = self.mic.as_ref().and_then(|m| m.volume.as_ref());
        MicView {
            devices: &self.inputs,
            disabled_devices: &self.disabled_inputs,
            device_order: &self.config.input_order,
            missing_devices: self.missing_inputs(),
            default_device_id: self.mic.as_ref().map(|m| m.endpoint.id.as_str()),
            volume: volume.and_then(|v| v.level().ok()),
            muted: volume.is_some_and(|v| v.muted().unwrap_or(false)),
            listen: self.mic.as_ref().is_some_and(|m| m.listen),
            policy_available: self.device_policy.is_some(),
            meter_note: if self.mic.as_ref().is_some_and(|m| m.bluetooth) {
                Some(MeterNote::Bluetooth)
            } else {
                self.meter_note
            },
            apps: &self.mic_apps,
            voz: self.mic.as_ref().map(|m| voz::view(&m.endpoint.id)),
        }
    }

    fn mic_json(&self) -> Value {
        serde_json::to_value(self.mic_view()).unwrap_or(Value::Null)
    }

    fn emit_mic(&self) {
        self.ui.emit(events::MIC_CHANGED, self.mic_json());
        if self.mic_osd_held {
            // Si cambió el silencio, que el aviso que se queda diga lo actual
            // (el hilo del aviso ignora lo que no cambia).
            let muted = self
                .mic
                .as_ref()
                .and_then(|m| m.volume.as_ref())
                .and_then(|v| v.muted().ok());
            if let Some(muted) = muted {
                self.ui.mic_osd_held_muted(muted);
            }
        }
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

    /// Salida que corresponde al canal: la primera conectada de su prioridad.
    /// Las que no ha ordenado van detrás, empezando por la predeterminada de
    /// Windows (igual que `rankedDevices` en la interfaz). `None` = el canal
    /// sigue al predeterminado, o no hay salidas.
    fn desired_output(&self, channel: &Channel) -> Option<String> {
        let first = channel.device_id.as_ref()?;
        let active = |id: &String| {
            self.outputs
                .iter()
                .find(|d| d.id.eq_ignore_ascii_case(id))
                .map(|d| d.id.clone())
        };
        std::iter::once(first)
            .chain(&channel.device_order)
            .chain(&self.default_output)
            .find_map(active)
            .or_else(|| self.outputs.first().map(|d| d.id.clone()))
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
        self.set_exe_volume(exe, state::effective_volume(channel));
    }

    fn apply_all(&self) {
        for exe in self.config.assignments.keys() {
            self.apply_exe(exe);
        }
    }

    /// Solo volúmenes (sin tocar salidas) de las apps de un canal.
    fn apply_channel_volumes(&self, channel_id: &str) {
        let Some(volume) = self.config.effective_volume(channel_id) else {
            return;
        };
        for exe in self.config.apps_in(channel_id) {
            self.set_exe_volume(&exe, volume);
        }
    }

    /// Si la app no tiene canal y el usuario no la dejó sin asignar a mano,
    /// la manda al canal que recibe su tipo (juego, chat, navegador, música).
    fn auto_assign(&mut self, exe: &str) {
        if self.config.assignments.contains_key(exe) || self.config.manual_unassigned.contains(exe)
        {
            return;
        }
        let pid = self.sessions_of(exe).next().map(|s| s.pid);
        // Llena la ruta del exe (la de los juegos dice de qué tienda es).
        self.app_name(exe, pid);
        let path = self.app_meta.get(exe).and_then(|m| m.path.as_deref());
        let Some(kind) = appkind::classify(exe, path) else {
            return;
        };
        let Some(channel) = self.config.auto_channel(kind).map(str::to_owned) else {
            return;
        };
        if self.config.assign(exe, Some(&channel)).is_ok() {
            self.apply_exe(exe);
            self.mark_dirty();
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
            json!({ "channels": channels, "unassigned": 0.0, "master": 0.0, "mic": 0.0, "micApps": {} }),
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
        let mut on_default: f32 = 0.0;
        for tracked in self.sessions.values() {
            let session = &tracked.session;
            // Windows da el pico *antes* del volumen de la sesión: se escala
            // por ese volumen (el del canal, o 0 si está en silencio) para que
            // el medidor muestre lo que de verdad suena.
            let peak = session.peak().unwrap_or(0.0) * session.volume().unwrap_or(1.0);
            let channel = session
                .exe
                .as_ref()
                .and_then(|exe| self.config.assignments.get(exe));
            match channel.and_then(|id| channels.get_mut(id.as_str())) {
                Some(level) => *level = level.max(peak),
                None => unassigned = unassigned.max(peak),
            }
            if self
                .default_output
                .as_deref()
                .is_some_and(|id| session.device_id.eq_ignore_ascii_case(id))
            {
                on_default = on_default.max(peak);
            }
        }
        // Maestro: lo que suena por la salida predeterminada × su volumen de
        // Windows (en silencio, nada). Se calcula así y no con el medidor del
        // dispositivo, que según el aparato puede medir antes de ese volumen.
        let master = self
            .master
            .as_ref()
            .filter(|m| !m.volume.muted().unwrap_or(false))
            .and_then(|m| m.volume.level().ok())
            .map_or(0.0, |level| on_default * level);
        // Micrófono: lo que capta (en silencio, nada) y lo que recibe cada app.
        let mic = self
            .mic
            .as_ref()
            .filter(|m| {
                !m.volume
                    .as_ref()
                    .is_some_and(|v| v.muted().unwrap_or(false))
            })
            .and_then(|m| m.meter.as_ref())
            .and_then(|meter| meter.peak().ok())
            .unwrap_or(0.0);
        let mut mic_apps: BTreeMap<&str, f32> = BTreeMap::new();
        for session in &self.mic_sessions {
            if let Some(exe) = session.exe.as_deref() {
                let peak = session.peak().unwrap_or(0.0);
                let level = mic_apps.entry(exe).or_insert(0.0);
                *level = level.max(peak);
            }
        }
        self.ui.emit(
            events::LEVELS,
            json!({
                "channels": channels,
                "unassigned": unassigned,
                "master": master,
                "mic": mic,
                "micApps": mic_apps,
            }),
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
            master: self.master_view(),
            channels,
            devices: &self.outputs,
            disabled_devices: &self.disabled_outputs,
            missing_devices: self.missing_outputs(),
            default_device_id: self.default_output.as_deref(),
            apps: &self.apps,
            settings: &self.config.settings,
            language: crate::i18n::code(),
            // El atajo del micrófono, solo si quedó registrado.
            mic_hotkey: self.config.mic_hotkey.filter(|_| self.mic_hotkey.is_some()),
            // Solo si las teclas se registraron: si Windows no lo dejó al
            // arrancar, la perilla no se ve activa (se guarda la elección).
            dial_channel_id: self
                .config
                .dial_channel
                .as_deref()
                .filter(|_| self.volume_keys.is_some()),
            update_notes: (self.config.last_version.as_deref() != Some(CURRENT_VERSION)).then(
                || NotesView {
                    version: CURRENT_VERSION,
                    notes: crate::changelog::notes_for(CURRENT_VERSION).unwrap_or(""),
                },
            ),
            policy_available: self.policy.is_some(),
            mic: self.mic_view(),
            voz_presets: &self.config.voz_presets,
            sound_presets: &self.config.sound_presets,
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

/// Los recordados que ni están conectados ni deshabilitados.
fn missing<'a>(
    known: &'a [DeviceInfo],
    active: &[DeviceInfo],
    disabled: &[DeviceInfo],
) -> Vec<&'a DeviceInfo> {
    let has = |list: &[DeviceInfo], id: &str| list.iter().any(|d| d.id.eq_ignore_ascii_case(id));
    known
        .iter()
        .filter(|k| !has(active, &k.id) && !has(disabled, &k.id))
        .collect()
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
