//! Ayudante de "Mejorar voz" y "Mejorar sonido": instala o quita el efecto
//! Mixer Voz en un micrófono y Mixer Sonido en una salida (ver `salida.rs`).
//! Es lo único de Mixer que pide administrador, y en los micrófonos solo toca:
//!
//! - `%ProgramFiles%\Mixer\Voz\` (la DLL; carpeta solo de administradores,
//!   para que ningún otro programa pueda reemplazarla);
//! - el registro del efecto en `HKLM\SOFTWARE\Classes` (CLSID y
//!   `AudioEngine\AudioProcessingObjects`);
//! - unos valores en `FxProperties` del micrófono elegido, con copia de lo
//!   que había en `HKLM\SOFTWARE\Mixer\Voz\Respaldo` para dejarlo igual al
//!   quitarlo;
//! - solo si Windows no carga el efecto sin ello: la mejora elegida en
//!   "Mejoras de audio" (Voice Clarity), que reemplaza los efectos del
//!   micrófono, y el valor que los apaga. También con copia.
//! - `HKLM\SOFTWARE\Mixer\Voz\Micros\{guid}` (ajustes de cada micrófono).
//!   Los usuarios del equipo pueden cambiar sus valores, para que Mixer los
//!   ajuste sin pedir administrador; el efecto los acota al leerlos.
//!
//! Después reinicia el servicio de audio de Windows para que lo cargue.
//!
//! Uso, desde una terminal de administrador:
//!
//! ```text
//! mixer-voz-setup lista
//! mixer-voz-setup instalar <micrófono>
//! mixer-voz-setup probar <micrófono>
//! mixer-voz-setup quitar <micrófono>
//! mixer-voz-setup quitar-todo
//! mixer-voz-setup ajuste <micrófono> <nombre> <valor>
//! mixer-voz-setup salidas
//! mixer-voz-setup instalar-salida <salida>
//! mixer-voz-setup probar-salida <salida>
//! mixer-voz-setup quitar-salida <salida>
//! mixer-voz-setup arreglar [<voz|sonido> <nuevo> <viejo|->]…
//! ```

#![deny(unsafe_code)]

mod arreglar;
mod salida;
mod sys;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use voz_dsp::{Settings, ids};
use windows_registry::{Key, LOCAL_MACHINE};

const CAPTURE: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Capture";
/// Así empiezan los ids de micrófono que usa Windows (y Mixer).
const ENDPOINT_PREFIX: &str = "{0.0.1.00000000}.";
const PKEY_NAME: &str = "{a45c254e-df1c-4efd-8020-67d146a850e0},2";
const PKEY_INTERFACE: &str = "{b3f8fa53-0004-438e-9003-51a46e139bfc},6";
/// PKEY_FX_StreamEffectClsid: el efecto de cada flujo (Windows 8.1+).
const FX_STREAM: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},5";
/// PKEY_FX_PreMixEffectClsid: lo mismo con el nombre antiguo; se usa si
/// Windows no carga el efecto con el moderno.
const FX_PREMIX: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},1";
/// PKEY_CompositeFX_StreamEffectClsid: lista de efectos por flujo (Windows 10+).
const FX_COMPOSITE: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},13";
/// PKEY_SFX_ProcessingModes_Supported_For_Streaming.
const SFX_MODES: &str = "{d3993a3f-99c2-4402-b5ec-a92a0367664b},5";
/// PKEY_AudioEndpoint_Disable_SysFx: 1 = efectos apagados ("Mejoras de
/// audio: Desactivado" en algunos micrófonos).
const DISABLE_SYSFX: &str = "{1da5d803-d492-4edd-8c23-e0c0ffee7f0e},5";
/// En `Properties`: la mejora elegida en "Mejoras de audio" (sin documentar).
/// Con Voice Clarity, Windows usa su procesamiento y no carga el nuestro.
const ENHANCEMENT: &str = "{c876062a-a276-4ed6-b15b-3962e69007f8},2";
/// Su estado (sin documentar); Windows lo vuelve a crear solo.
const ENHANCEMENT_STATE: &str = "{c876062a-a276-4ed6-b15b-3962e69007f8},3";
/// AUDIO_SIGNALPROCESSINGMODE_DEFAULT. Sin "raw": quien pide el micro en
/// crudo lo recibe sin efectos, como debe ser.
const MODE_DEFAULT: &str = "{C18E2F7E-933D-4965-B7D1-1EEF228D2AF3}";

const KEY_QUERY_VALUE: u32 = 0x0001;
const KEY_SET_VALUE: u32 = 0x0002;

/// En el respaldo: nombres que no existían (al quitar se borran).
const ABSENT: &str = "(no existían)";
/// La DLL del efecto, dentro del ayudante (ver `build.rs`). Vacía en una
/// compilación de desarrollo sin el efecto compilado.
const DLL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/mixer_voz.dll"));

type Res<T> = Result<T, String>;

/// Windows no cargó el efecto (se dejó todo como estaba). Mixer lo
/// distingue de los demás errores por el código de salida 2.
const NOT_LOADED: &str = "Windows no cargó Mixer Voz en este micrófono; quedó como estaba.";

/// El micrófono ya tiene un efecto del fabricante en el sitio del nuestro:
/// no se toca nada. Código de salida 3.
const VENDOR_EFFECT: &str =
    "este micrófono ya tiene un efecto del fabricante y Mixer Voz aún no puede convivir con él; no se cambió nada.";

/// Lo mismo en una salida.
const NOT_LOADED_OUTPUT: &str = "Windows no cargó Mixer Sonido en esta salida; quedó como estaba.";

/// La salida ya tiene otro efecto en el hueco del nuestro. Código 3.
const VENDOR_EFFECT_OUTPUT: &str =
    "esta salida ya tiene otro efecto en el sitio de Mixer Sonido y aún no puede convivir con él; no se cambió nada.";

fn main() -> ExitCode {
    sys::harden_dll_search();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if e == NOT_LOADED || e == NOT_LOADED_OUTPUT => {
            eprintln!("✘ {e}");
            ExitCode::from(2)
        }
        Err(e) if e == VENDOR_EFFECT || e == VENDOR_EFFECT_OUTPUT => {
            eprintln!("✘ {e}");
            ExitCode::from(3)
        }
        Err(e) => {
            eprintln!("Error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Res<()> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["lista"] => list(),
        ["instalar", mic] => install(&endpoint_guid(mic)?),
        ["probar", mic] => probe_command(&endpoint_guid(mic)?),
        ["quitar", mic] => remove_both(&[endpoint_guid(mic)?], &[]),
        ["quitar-todo"] => remove_both(&installed()?, &salida::installed()?),
        ["salidas"] => salida::list(),
        ["instalar-salida", out] => salida::install(&salida::output_guid(out)?),
        ["probar-salida", out] => salida::probe_command(&salida::output_guid(out)?),
        ["quitar-salida", out] => remove_both(&[], &[salida::output_guid(out)?]),
        ["ajuste-salida", out, name, value] => {
            salida::set_value(&salida::output_guid(out)?, name, value)
        }
        ["arreglar", tasks @ ..] => arreglar::run(tasks),
        ["ajuste", mic, name, value] => set_value(&endpoint_guid(mic)?, name, value),
        _ => Err(USAGE.into()),
    }
}

const USAGE: &str = "uso:
  mixer-voz-setup lista
  mixer-voz-setup instalar <micrófono>
  mixer-voz-setup probar <micrófono>
  mixer-voz-setup quitar <micrófono>
  mixer-voz-setup quitar-todo
  mixer-voz-setup ajuste <micrófono> <nombre> <valor>
  mixer-voz-setup salidas
  mixer-voz-setup instalar-salida <salida>
  mixer-voz-setup probar-salida <salida>
  mixer-voz-setup quitar-salida <salida>
  mixer-voz-setup ajuste-salida <salida> <nombre> <valor>
  mixer-voz-setup arreglar [<voz|sonido> <nuevo> <viejo|->]… (lo usa Mixer)
<micrófono> es el id que muestra `lista`; <salida>, el que muestra `salidas`.
<nombre>: Activo, Graves, CorteHz, Ruido (0-100), Puerta, PuertaDb (dB bajo cero),
  Ecualizador, Eq1Db… (décimas de dB), DeEsser, Nivelar, Ganancia, Orden…
<nombre> de salida: Activo, Ecualizador, Eq1Db…, Nivelar, NivelarCantidad,
  Potenciar, PotenciarPct (100-300), Proteccion, ProteccionDb (dB bajo el máximo)";

/// ¿Está conectado el micrófono? (DEVICE_STATE_ACTIVE)
fn is_active(guid: &str) -> bool {
    LOCAL_MACHINE
        .open(endpoint_path(guid))
        .is_ok_and(|k| k.get_u32("DeviceState").ok() == Some(1))
}

/// Acepta `{0.0.1.00000000}.{guid}` o `{guid}`; devuelve `{guid}` en
/// minúsculas (el nombre de la clave del micrófono).
fn endpoint_guid(arg: &str) -> Res<String> {
    let guid = arg.strip_prefix(ENDPOINT_PREFIX).unwrap_or(arg);
    let inner = guid
        .strip_prefix('{')
        .and_then(|g| g.strip_suffix('}'))
        .ok_or("el micrófono debe ser un id como los de `lista`")?;
    let valid = inner.len() == 36
        && inner.char_indices().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        });
    if !valid {
        return Err("el micrófono debe ser un id como los de `lista`".into());
    }
    Ok(format!("{{{}}}", inner.to_ascii_lowercase()))
}

fn endpoint_path(guid: &str) -> String {
    format!(r"{CAPTURE}\{guid}")
}

fn fx_path(guid: &str) -> String {
    format!(r"{CAPTURE}\{guid}\FxProperties")
}

fn props_path(guid: &str) -> String {
    format!(r"{CAPTURE}\{guid}\Properties")
}

fn backup_path(guid: &str) -> String {
    format!(r"{}\{guid}", backup_root())
}

/// Copia de lo que se toca en `Properties`.
fn props_backup_path(guid: &str) -> String {
    format!(r"{}\Propiedades", backup_path(guid))
}

/// Una clave de Windows para leer y cambiar valores (lo que permite a los
/// administradores en las de los micrófonos).
fn open_values(path: &str) -> windows_registry::Result<Key> {
    LOCAL_MACHINE
        .options()
        .access(KEY_QUERY_VALUE | KEY_SET_VALUE)
        .open(path)
}

fn backup_root() -> String {
    format!(r"{}\Respaldo", ids::SETTINGS_KEY)
}

fn clsid_key(clsid: &str) -> String {
    format!(r"SOFTWARE\Classes\CLSID\{clsid}")
}

fn apo_key(clsid: &str) -> String {
    format!(r"SOFTWARE\Classes\AudioEngine\AudioProcessingObjects\{clsid}")
}

/// Los dos efectos de la DLL: (CLSID, nombre).
const EFFECTS: [(&str, &str); 2] = [
    (ids::APO_CLSID, "Mixer Voz"),
    (ids::SOUND_CLSID, "Mixer Sonido"),
];

fn is_ours(fx: &Key, slot: &str) -> bool {
    holds_only(fx, slot, ids::APO_CLSID)
}

/// ¿Está en `slot` solo el efecto `clsid`? Puede estar como texto o como
/// lista (la forma compuesta, que Windows pide en algunos dispositivos): si
/// no se reconoce en las dos, al reinstalar parecería de otro programa.
fn holds_only(fx: &Key, slot: &str, clsid: &str) -> bool {
    let same = |v: &str| v.trim_end_matches('\0').eq_ignore_ascii_case(clsid);
    if let Ok(list) = fx.get_multi_string(slot) {
        let list: Vec<&String> = list.iter().filter(|v| !v.is_empty()).collect();
        if !list.is_empty() {
            return list.iter().all(|v| same(v));
        }
    }
    fx.get_string(slot).is_ok_and(|v| same(&v))
}

// --- lista ------------------------------------------------------------------------

fn list() -> Res<()> {
    let capture = LOCAL_MACHINE
        .open(CAPTURE)
        .map_err(|e| format!("no se pudo leer la lista de micrófonos: {e}"))?;
    let keys = capture.keys().map_err(|e| e.to_string())?;
    for guid in keys {
        let Ok(endpoint) = capture.open(&guid) else {
            continue;
        };
        // DEVICE_STATE_ACTIVE
        if endpoint.get_u32("DeviceState").ok() != Some(1) {
            continue;
        }
        let props = endpoint.open("Properties").ok();
        let text = |name| props.as_ref().and_then(|p| p.get_string(name).ok());
        let name = text(PKEY_NAME).unwrap_or_default();
        let device = text(PKEY_INTERFACE).unwrap_or_default();
        let ours = endpoint
            .open("FxProperties")
            .is_ok_and(|fx| is_ours(&fx, FX_STREAM) || is_ours(&fx, FX_PREMIX));
        let mark = if ours { "  [Mixer Voz instalado]" } else { "" };
        println!("{name} ({device}){mark}\n  {ENDPOINT_PREFIX}{guid}");
    }
    Ok(())
}

// --- instalar -------------------------------------------------------------------

fn install(guid: &str) -> Res<()> {
    LOCAL_MACHINE
        .open(endpoint_path(guid))
        .map_err(|_| "no existe ese micrófono (mira `lista`)".to_string())?;
    // No se envuelven efectos del fabricante: si su hueco está ocupado por
    // otro, no se toca nada (ni siquiera se crean los ajustes).
    if let Ok(fx) = LOCAL_MACHINE.open(fx_path(guid)) {
        for slot in [FX_STREAM, FX_PREMIX] {
            if fx.get_value(slot).is_ok() && !is_ours(&fx, slot) {
                let other = fx.get_string(slot).unwrap_or_default();
                println!("Este micrófono ya tiene un efecto del fabricante: {other}");
                return Err(VENDOR_EFFECT.into());
            }
        }
    }
    LOCAL_MACHINE
        .create(ids::SETTINGS_KEY)
        .map_err(|e| format!("hace falta una terminal de administrador ({e})"))?;
    create_settings(guid)?;

    let fx = LOCAL_MACHINE
        .options()
        .access(KEY_QUERY_VALUE | KEY_SET_VALUE)
        .create()
        .open(fx_path(guid))
        .map_err(|e| format!("no se pudo abrir FxProperties del micrófono: {e}"))?;
    let props = open_values(&props_path(guid))
        .map_err(|e| format!("no se pudo abrir Properties del micrófono: {e}"))?;
    back_up(
        &backup_path(guid),
        &fx,
        &[FX_STREAM, SFX_MODES, FX_PREMIX, FX_COMPOSITE, DISABLE_SYSFX],
    )?;
    back_up(
        &props_backup_path(guid),
        &props,
        &[ENHANCEMENT, ENHANCEMENT_STATE],
    )?;

    let dll = copy_dll()?;
    register(&dll)?;
    let write = |e| format!("no se pudo escribir en FxProperties: {e}");

    // Se prueban formas de ponerlo, cada una sumada a la anterior, hasta
    // que Windows lo cargue. Las mejoras de Windows solo se tocan si hace
    // falta (paso 2).
    let blocked =
        fx.get_u32(DISABLE_SYSFX).is_ok_and(|v| v != 0) || props.get_value(ENHANCEMENT).is_ok();
    let mut loaded = false;
    for step in 1..=4 {
        let (label, written) = match step {
            1 => (
                "forma moderna",
                fx.set_string(FX_STREAM, ids::APO_CLSID)
                    .and_then(|()| fx.set_multi_string(SFX_MODES, &[MODE_DEFAULT])),
            ),
            2 if !blocked => continue,
            2 => {
                println!("Windows tiene sus propias mejoras en este micrófono: las quito.");
                (
                    "forma moderna sin las mejoras de Windows",
                    unblock(&fx, &props),
                )
            }
            3 => ("forma clásica", fx.set_string(FX_PREMIX, ids::APO_CLSID)),
            _ => (
                "lista compuesta",
                fx.set_multi_string(FX_COMPOSITE, &[ids::APO_CLSID]),
            ),
        };
        written.map_err(write)?;
        println!("Probando la {label}…");
        // Desde antes de reiniciar: si una app ya usa el micrófono, Windows
        // carga el efecto en cuanto vuelve el audio.
        let since = ids::now_secs();
        sys::restart_audio()?;
        // Un error al abrir el micro también es "no funcionó": nunca se
        // deja el micrófono a medias.
        loaded = probe(guid, since).unwrap_or_else(|e| {
            println!("  Error al comprobar: {e}");
            false
        });
        if loaded {
            println!("Funcionó con la {label}.");
            break;
        }
    }
    if !loaded {
        remove_both(&[guid.to_string()], &[])?;
        return Err(NOT_LOADED.into());
    }
    remove_old_dlls(Some(&dll));
    println!("✔ Windows cargó Mixer Voz en el micrófono.");
    println!("  Ajustes: {:?}", read_settings(guid));
    Ok(())
}

/// Enciende los efectos y quita la mejora elegida de Windows (Voice
/// Clarity), que reemplaza los efectos del micrófono. Ya hay copia.
fn unblock(fx: &Key, props: &Key) -> windows_registry::Result<()> {
    if fx.get_u32(DISABLE_SYSFX).is_ok_and(|v| v != 0) {
        fx.set_u32(DISABLE_SYSFX, 0)?;
    }
    for name in [ENHANCEMENT, ENHANCEMENT_STATE] {
        if props.get_value(name).is_ok() {
            props.remove_value(name)?;
        }
    }
    Ok(())
}

/// Abre el micrófono un momento y mira si el efecto se preparó en él: lo
/// anota en sus ajustes al hacerlo ([`ids::LOADED_VALUE`]).
fn probe(guid: &str, since: u64) -> Res<bool> {
    println!("Comprobando: abro el micrófono un momento (sin escuchar nada)…");
    let id = format!("{ENDPOINT_PREFIX}{guid}");
    let key = ids::mic_key(guid).ok_or("micrófono inválido")?;
    sys::with_endpoint_open(&id, Duration::from_secs(6), || {
        LOCAL_MACHINE
            .open(&key)
            .and_then(|k| k.get_u64(ids::LOADED_VALUE))
            .is_ok_and(|t| t >= since)
    })
}

fn probe_command(guid: &str) -> Res<()> {
    if probe(guid, ids::now_secs())? {
        println!("✔ Mixer Voz está funcionando en ese micrófono.");
    } else {
        println!("✘ Mixer Voz no está cargado en ese micrófono.");
    }
    Ok(())
}

/// Guarda cómo estaba cada valor antes de tocarlo (solo la primera vez: al
/// reinstalar no se pisa el respaldo original).
fn back_up(path: &str, source: &Key, names: &[&str]) -> Res<()> {
    let backup = LOCAL_MACHINE
        .create(path)
        .map_err(|e| format!("no se pudo guardar el respaldo: {e}"))?;
    let mut absent = backup.get_multi_string(ABSENT).unwrap_or_default();
    for name in names {
        let recorded = backup.get_value(name).is_ok() || absent.iter().any(|a| a == name);
        if recorded {
            continue;
        }
        match source.get_value(name) {
            Ok(value) => backup.set_value(name, &value),
            Err(_) => {
                absent.push((*name).to_string());
                backup.set_multi_string(ABSENT.to_string(), &absent)
            }
        }
        .map_err(|e| format!("no se pudo guardar el respaldo: {e}"))?;
    }
    Ok(())
}

fn install_dir() -> Res<PathBuf> {
    let base = std::env::var_os("ProgramFiles").ok_or("falta %ProgramFiles%")?;
    Ok(Path::new(&base).join("Mixer").join("Voz"))
}

/// Copia la DLL con un nombre según su contenido: si el motor de audio aún
/// tiene cargada la anterior, la nueva no choca con ella.
fn copy_dll() -> Res<PathBuf> {
    if DLL.is_empty() {
        return Err("este ayudante se compiló sin el efecto (compila antes mixer-voz)".into());
    }
    let bytes = DLL;
    let dir = install_dir()?;
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("no se pudo crear {}: {e}", dir.display()))?;
    let target = dir.join(format!("mixer-voz-{:016x}.dll", fnv1a(bytes)));
    if !target.exists() {
        std::fs::write(&target, bytes)
            .map_err(|e| format!("no se pudo copiar la DLL a {}: {e}", target.display()))?;
    }
    Ok(target)
}

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, b| {
        (hash ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn err(e: impl std::fmt::Display) -> String {
    format!("no se pudo registrar el efecto: {e}")
}

/// Registra los dos efectos con la DLL `dll`: los dos viven en ella, y al
/// instalar una DLL nueva las viejas se borran, así que ninguno puede
/// quedarse apuntando a una que ya no existe.
fn register(dll: &Path) -> Res<()> {
    register_version(dll, ids::EFFECT_VERSION)
}

fn register_version(dll: &Path, version: u32) -> Res<()> {
    EFFECTS
        .iter()
        .try_for_each(|(clsid, name)| register_one(dll, clsid, name, version))
}

fn register_one(dll: &Path, id: &str, name: &str, version: u32) -> Res<()> {
    let clsid = LOCAL_MACHINE.create(clsid_key(id)).map_err(err)?;
    clsid.set_string("", name).map_err(err)?;
    clsid.set_u32(ids::VERSION_VALUE, version).map_err(err)?;
    let server = clsid.create("InprocServer32").map_err(err)?;
    server.set_string("", dll.to_string_lossy()).map_err(err)?;
    server.set_string("ThreadingModel", "Both").map_err(err)?;

    let flags = match id == ids::APO_CLSID {
        true => ids::APO_FLAGS,
        false => ids::SOUND_FLAGS,
    };
    let apo = LOCAL_MACHINE.create(apo_key(id)).map_err(err)?;
    apo.set_string("FriendlyName", name).map_err(err)?;
    apo.set_string("Copyright", "Mixer (MIT)").map_err(err)?;
    for (name, value) in [
        ("MajorVersion", 1),
        ("MinorVersion", 0),
        ("Flags", flags),
        ("MinInputConnections", 1),
        ("MaxInputConnections", 1),
        ("MinOutputConnections", 1),
        ("MaxOutputConnections", 1),
        ("MaxInstances", u32::MAX),
        ("NumAPOInterfaces", 1),
    ] {
        apo.set_u32(name, value).map_err(err)?;
    }
    apo.set_string("APOInterface0", ids::APO_INTERFACE)
        .map_err(err)?;
    Ok(())
}

// --- quitar -------------------------------------------------------------------------

/// Micrófonos con respaldo (= con el efecto puesto).
fn installed() -> Res<Vec<String>> {
    match LOCAL_MACHINE.open(backup_root()) {
        Ok(root) => Ok(root.keys().map_err(|e| e.to_string())?.collect()),
        Err(_) => Ok(Vec::new()),
    }
}

/// Quita Mixer Voz de los micrófonos `mics` y Mixer Sonido de las salidas
/// `outputs`, y lo que ya no use nadie (registro, DLL, ajustes).
fn remove_both(mics: &[String], outputs: &[String]) -> Res<()> {
    if mics.is_empty() && outputs.is_empty() {
        println!("Mixer Voz y Mixer Sonido no están instalados en ningún dispositivo.");
        return Ok(());
    }
    // Se sigue aunque uno falle, para no dejar a medias los demás ni la DLL
    // y el registro de los efectos.
    let mut failed = Vec::new();
    for guid in outputs {
        if let Err(e) = salida::restore(guid) {
            println!("  {guid}: {e}");
            failed.push(e);
        }
    }
    for guid in mics {
        let gone = LOCAL_MACHINE.open(endpoint_path(guid)).is_err();
        match restore(guid) {
            Ok(()) => {}
            // El micrófono ya no existe (se quitó su driver): no hay nada
            // que dejar como estaba; solo se olvida su respaldo.
            Err(_) if gone => {
                let _ = LOCAL_MACHINE.remove_tree(backup_path(guid));
            }
            Err(e) => {
                println!("  {guid}: {e}");
                failed.push(e);
                continue;
            }
        }
        if let Some(key) = ids::mic_key(guid) {
            let _ = LOCAL_MACHINE.remove_tree(key);
        }
    }
    let no_mics = installed()?.is_empty();
    let no_outputs = salida::installed()?.is_empty();
    let last = no_mics && no_outputs;
    if last {
        // Nadie los usa: fuera el registro de los dos efectos.
        for (clsid, _) in EFFECTS {
            let _ = LOCAL_MACHINE.remove_tree(clsid_key(clsid));
            let _ = LOCAL_MACHINE.remove_tree(apo_key(clsid));
        }
    }
    sys::restart_audio()?;
    if no_mics {
        let _ = LOCAL_MACHINE.remove_tree(ids::SETTINGS_KEY);
    }
    if no_outputs {
        let _ = LOCAL_MACHINE.remove_tree(ids::SOUND_KEY);
    }
    if last {
        remove_old_dlls(None);
        let _ = LOCAL_MACHINE.remove_tree(r"SOFTWARE\Mixer");
    }
    if let Some(e) = failed.into_iter().next() {
        return Err(e);
    }
    println!("Listo: quedó como estaba.");
    Ok(())
}

/// Deja el micrófono como estaba antes de instalar.
fn restore(guid: &str) -> Res<()> {
    let path = backup_path(guid);
    let backup = LOCAL_MACHINE
        .open(&path)
        .map_err(|_| "Mixer Voz no está instalado en ese micrófono".to_string())?;
    let fx = open_values(&fx_path(guid))
        .map_err(|e| format!("no se pudo abrir FxProperties del micrófono: {e}"))?;
    put_back(&backup, &fx)?;
    if let Ok(saved) = LOCAL_MACHINE.open(props_backup_path(guid)) {
        let props = open_values(&props_path(guid))
            .map_err(|e| format!("no se pudo abrir Properties del micrófono: {e}"))?;
        put_back(&saved, &props)?;
    }
    LOCAL_MACHINE
        .remove_tree(&path)
        .map_err(|e| format!("no se pudo borrar el respaldo: {e}"))
}

/// Copia los valores de `backup` a `target` y borra los que no existían.
fn put_back(backup: &Key, target: &Key) -> Res<()> {
    let values = backup.values().map_err(|e| e.to_string())?;
    for (name, value) in values {
        if name == ABSENT {
            for absent in backup.get_multi_string(ABSENT).unwrap_or_default() {
                let _ = target.remove_value(&absent);
            }
        } else {
            target
                .set_value(&name, &value)
                .map_err(|e| format!("no se pudo restaurar {name}: {e}"))?;
        }
    }
    Ok(())
}

/// Borra las DLL que ya no se usan (`keep` es la actual). Si el motor de
/// audio aún tiene alguna cargada, se queda hasta la próxima vez.
fn remove_old_dlls(keep: Option<&Path>) {
    let Ok(dir) = install_dir() else { return };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let ours = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("mixer-voz-") && n.ends_with(".dll"));
        if ours && Some(path.as_path()) != keep {
            let _ = std::fs::remove_file(&path);
        }
    }
    if keep.is_none() {
        let _ = std::fs::remove_dir(&dir);
        if let Some(parent) = dir.parent() {
            let _ = std::fs::remove_dir(parent);
        }
    }
}

// --- ajustes y servicio -----------------------------------------------------------

/// Crea los ajustes del micrófono (sin pisar los que ya tenga) y deja que
/// los usuarios cambien sus valores.
fn create_settings(guid: &str) -> Res<()> {
    let path = ids::mic_key(guid).ok_or("micrófono inválido")?;
    LOCAL_MACHINE
        .create(ids::MICS_KEY)
        .map_err(|e| format!("no se pudieron crear los ajustes: {e}"))?;
    sys::let_users_set_values(ids::MICS_KEY)?;
    let key = LOCAL_MACHINE
        .create(&path)
        .map_err(|e| format!("no se pudieron crear los ajustes: {e}"))?;
    let mut failed = None;
    Settings::default().write(|name, value| {
        if key.get_u32(name).is_err()
            && let Err(e) = key.set_u32(name, value)
        {
            failed = Some(format!("no se pudieron crear los ajustes: {e}"));
        }
    });
    if let Some(e) = failed {
        return Err(e);
    }
    // El ajuste general de la fase 1 ya no se usa.
    if let Ok(general) = LOCAL_MACHINE.create(ids::SETTINGS_KEY) {
        let _ = general.remove_value(ids::CUTOFF_VALUE);
    }
    Ok(())
}

/// Los ajustes del micrófono como los verá el efecto.
fn read_settings(guid: &str) -> Settings {
    match ids::mic_key(guid).and_then(|p| LOCAL_MACHINE.open(p).ok()) {
        Some(key) => Settings::read(|name| key.get_u32(name).ok()),
        None => Settings::default(),
    }
}

/// Cambia un ajuste de un micrófono. No hace falta administrador: es lo
/// mismo que hará Mixer. Se aplica en vivo.
fn set_value(guid: &str, name: &str, value: &str) -> Res<()> {
    // Solo los nombres que conoce el efecto.
    let mut names = Vec::new();
    Settings::default().write(|n, _| names.push(n.to_string()));
    let name = names
        .iter()
        .find(|n| n.eq_ignore_ascii_case(name))
        .ok_or(USAGE)?;
    // Con signo para las ganancias (se guardan en complemento a dos).
    let value: u32 = match value.parse::<u32>() {
        Ok(v) => v,
        Err(_) => value
            .parse::<i32>()
            .map(|v| v as u32)
            .map_err(|_| "el valor debe ser un número")?,
    };
    let path = ids::mic_key(guid).ok_or("micrófono inválido")?;
    LOCAL_MACHINE
        .options()
        .access(KEY_QUERY_VALUE | KEY_SET_VALUE)
        .open(path)
        .and_then(|key| key.set_u32(name, value))
        .map_err(|e| format!("Mixer Voz no está instalado en ese micrófono ({e})"))?;
    println!("Ajustes: {:?}", read_settings(guid));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_de_microfono() {
        let guid = "{B2157144-bcaf-4a0c-83fd-931251a5f68d}";
        let want = "{b2157144-bcaf-4a0c-83fd-931251a5f68d}";
        assert_eq!(endpoint_guid(guid).unwrap(), want);
        assert_eq!(
            endpoint_guid(&format!("{ENDPOINT_PREFIX}{guid}")).unwrap(),
            want
        );
        for bad in [
            "",
            "b2157144-bcaf-4a0c-83fd-931251a5f68d",
            "{b2157144-bcaf-4a0c-83fd-931251a5f68}",
            "{b2157144xbcaf-4a0c-83fd-931251a5f68d}",
            r"{b2157144-bcaf-4a0c-83fd-931251a5f6\d}",
            "{0.0.0.00000000}.{b2157144-bcaf-4a0c-83fd-931251a5f68d}",
        ] {
            assert!(endpoint_guid(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn reconoce_su_efecto_como_texto_y_como_lista() {
        let path = format!(r"Software\MixerVozPrueba-{}", std::process::id());
        let key = windows_registry::CURRENT_USER.create(&path).unwrap();
        key.set_string("texto", ids::SOUND_CLSID).unwrap();
        key.set_multi_string("lista", &[ids::SOUND_CLSID]).unwrap();
        key.set_multi_string("mezcla", &[ids::SOUND_CLSID, "{otro}"]).unwrap();
        key.set_string("otro", "{8FA68DBE-C6EE-440D-93E7-58F66CF9B355}").unwrap();
        assert!(holds_only(&key, "texto", ids::SOUND_CLSID));
        assert!(holds_only(&key, "lista", ids::SOUND_CLSID));
        assert!(!holds_only(&key, "mezcla", ids::SOUND_CLSID));
        assert!(!holds_only(&key, "otro", ids::SOUND_CLSID));
        assert!(!holds_only(&key, "no-existe", ids::SOUND_CLSID));
        drop(key);
        windows_registry::CURRENT_USER.remove_tree(&path).unwrap();
    }

    #[test]
    fn el_nombre_de_la_dll_depende_del_contenido() {
        assert_ne!(fnv1a(b"a"), fnv1a(b"b"));
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
    }
}
