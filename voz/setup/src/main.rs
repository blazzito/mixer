//! Ayudante de "Mejorar voz": instala o quita el efecto Mixer Voz en un
//! micrófono. Es lo único de Mixer que pide administrador, y solo toca:
//!
//! - `%ProgramFiles%\Mixer\Voz\` (la DLL; carpeta solo de administradores,
//!   para que ningún otro programa pueda reemplazarla);
//! - el registro del efecto en `HKLM\SOFTWARE\Classes` (CLSID y
//!   `AudioEngine\AudioProcessingObjects`);
//! - tres valores en `FxProperties` del micrófono elegido, con copia de lo
//!   que había en `HKLM\SOFTWARE\Mixer\Voz\Respaldo` para dejarlo igual al
//!   quitarlo;
//! - `HKLM\SOFTWARE\Mixer\Voz` (ajustes del efecto).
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
//! mixer-voz-setup corte <Hz>
//! ```

#![deny(unsafe_code)]

mod sys;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Duration;

use voz_dsp::ids;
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
/// AUDIO_SIGNALPROCESSINGMODE_DEFAULT. Sin "raw": quien pide el micro en
/// crudo lo recibe sin efectos, como debe ser.
const MODE_DEFAULT: &str = "{C18E2F7E-933D-4965-B7D1-1EEF228D2AF3}";

const KEY_QUERY_VALUE: u32 = 0x0001;
const KEY_SET_VALUE: u32 = 0x0002;

/// En el respaldo: nombres que no existían (al quitar se borran).
const ABSENT: &str = "(no existían)";
/// Nombre con que cargo compila la DLL, junto a este ejecutable.
const DLL_BUILT: &str = "mixer_voz.dll";

type Res<T> = Result<T, String>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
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
        ["quitar", mic] => remove(&[endpoint_guid(mic)?]),
        ["quitar-todo"] => remove(&installed()?),
        ["corte", hz] => set_cutoff(hz),
        _ => Err(USAGE.into()),
    }
}

const USAGE: &str = "uso:
  mixer-voz-setup lista
  mixer-voz-setup instalar <micrófono>
  mixer-voz-setup probar <micrófono>
  mixer-voz-setup quitar <micrófono>
  mixer-voz-setup quitar-todo
  mixer-voz-setup corte <Hz>
<micrófono> es el id que muestra `lista`.";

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

fn backup_root() -> String {
    format!(r"{}\Respaldo", ids::SETTINGS_KEY)
}

fn clsid_key() -> String {
    format!(r"SOFTWARE\Classes\CLSID\{}", ids::APO_CLSID)
}

fn apo_key() -> String {
    format!(
        r"SOFTWARE\Classes\AudioEngine\AudioProcessingObjects\{}",
        ids::APO_CLSID
    )
}

fn is_ours(fx: &Key, slot: &str) -> bool {
    fx.get_string(slot)
        .is_ok_and(|v| v.eq_ignore_ascii_case(ids::APO_CLSID))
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
    let settings = LOCAL_MACHINE
        .create(ids::SETTINGS_KEY)
        .map_err(|e| format!("hace falta una terminal de administrador ({e})"))?;
    if settings.get_u32(ids::CUTOFF_VALUE).is_err() {
        settings
            .set_u32(ids::CUTOFF_VALUE, ids::DEFAULT_CUTOFF_HZ)
            .map_err(|e| e.to_string())?;
    }

    let fx = LOCAL_MACHINE
        .options()
        .access(KEY_QUERY_VALUE | KEY_SET_VALUE)
        .create()
        .open(fx_path(guid))
        .map_err(|e| format!("no se pudo abrir FxProperties del micrófono: {e}"))?;
    // La prueba de concepto no envuelve efectos del fabricante: si el hueco
    // está ocupado por otro, no se toca nada.
    for slot in [FX_STREAM, FX_PREMIX] {
        if fx.get_value(slot).is_ok() && !is_ours(&fx, slot) {
            let other = fx.get_string(slot).unwrap_or_default();
            return Err(format!(
                "este micrófono ya tiene un efecto del fabricante ({other}).                  Envolverlo llega en la siguiente fase; no se cambió nada."
            ));
        }
    }
    back_up(guid, &fx, &[FX_STREAM, SFX_MODES, FX_PREMIX, FX_COMPOSITE])?;

    let dll = copy_dll()?;
    register(&dll)?;
    let write = |e| format!("no se pudo escribir en FxProperties: {e}");

    // Se prueban formas de ponerlo, cada una sumada a la anterior, hasta
    // que Windows lo cargue.
    let mut loaded = false;
    for step in 1..=3 {
        let (label, written) = match step {
            1 => (
                "forma moderna",
                fx.set_string(FX_STREAM, ids::APO_CLSID)
                    .and_then(|()| fx.set_multi_string(SFX_MODES, &[MODE_DEFAULT])),
            ),
            2 => ("forma clásica", fx.set_string(FX_PREMIX, ids::APO_CLSID)),
            _ => (
                "lista compuesta",
                fx.set_multi_string(FX_COMPOSITE, &[ids::APO_CLSID]),
            ),
        };
        written.map_err(write)?;
        println!("Probando la {label}…");
        sys::restart_audio()?;
        // Un error al abrir el micro también es "no funcionó": nunca se
        // deja el micrófono a medias.
        loaded = probe(guid).unwrap_or_else(|e| {
            println!("  Error al comprobar: {e}");
            false
        });
        if loaded {
            println!("Funcionó con la {label}.");
            break;
        }
    }
    if !loaded {
        println!("✘ Windows no cargó Mixer Voz en este micrófono. Lo dejo como estaba.");
        return remove(&[guid.to_string()]);
    }
    remove_old_dlls(Some(&dll));
    println!(
        "✔ Windows cargó Mixer Voz en el micrófono (filtro de graves a {} Hz).",
        current_cutoff()
    );
    Ok(())
}

/// Abre el micrófono un momento y mira si el motor de audio cargó la DLL.
fn probe(guid: &str) -> Res<bool> {
    println!("Comprobando: abro el micrófono un momento (sin escuchar nada)…");
    let id = format!("{ENDPOINT_PREFIX}{guid}");
    sys::with_mic_open(&id, Duration::from_secs(6), apo_loaded)
}

fn probe_command(guid: &str) -> Res<()> {
    if probe(guid)? {
        println!("✔ Mixer Voz está funcionando en ese micrófono.");
    } else {
        println!("✘ Mixer Voz no está cargado en ese micrófono.");
    }
    Ok(())
}

/// ¿Tiene el motor de audio (audiodg.exe) cargada alguna DLL de Mixer Voz?
fn apo_loaded() -> bool {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let tasklist = Path::new(&root).join("System32").join("tasklist.exe");
    Command::new(tasklist)
        .args([
            "/fi",
            "imagename eq audiodg.exe",
            "/m",
            "mixer-voz-*",
            "/fo",
            "csv",
            "/nh",
        ])
        .output()
        .is_ok_and(|out| {
            String::from_utf8_lossy(&out.stdout)
                .to_ascii_lowercase()
                .contains("audiodg.exe")
        })
}

/// Guarda cómo estaba cada valor antes de tocarlo (solo la primera vez: al
/// reinstalar no se pisa el respaldo original).
fn back_up(guid: &str, fx: &Key, names: &[&str]) -> Res<()> {
    let backup = LOCAL_MACHINE
        .create(format!(r"{}\{guid}", backup_root()))
        .map_err(|e| format!("no se pudo guardar el respaldo: {e}"))?;
    let mut absent = backup.get_multi_string(ABSENT).unwrap_or_default();
    for name in names {
        let recorded = backup.get_value(name).is_ok() || absent.iter().any(|a| a == name);
        if recorded {
            continue;
        }
        match fx.get_value(name) {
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
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let source = exe.with_file_name(DLL_BUILT);
    let bytes =
        std::fs::read(&source).map_err(|e| format!("no se encontró {} ({e})", source.display()))?;
    let dir = install_dir()?;
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("no se pudo crear {}: {e}", dir.display()))?;
    let target = dir.join(format!("mixer-voz-{:016x}.dll", fnv1a(&bytes)));
    if !target.exists() {
        std::fs::write(&target, &bytes)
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

fn register(dll: &Path) -> Res<()> {
    let clsid = LOCAL_MACHINE.create(clsid_key()).map_err(err)?;
    clsid.set_string("", "Mixer Voz").map_err(err)?;
    let server = clsid.create("InprocServer32").map_err(err)?;
    server.set_string("", dll.to_string_lossy()).map_err(err)?;
    server.set_string("ThreadingModel", "Both").map_err(err)?;

    let apo = LOCAL_MACHINE.create(apo_key()).map_err(err)?;
    apo.set_string("FriendlyName", "Mixer Voz").map_err(err)?;
    apo.set_string("Copyright", "Mixer (MIT)").map_err(err)?;
    for (name, value) in [
        ("MajorVersion", 1),
        ("MinorVersion", 0),
        ("Flags", 14), // APO_FLAG_DEFAULT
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

fn remove(guids: &[String]) -> Res<()> {
    if guids.is_empty() {
        println!("Mixer Voz no está instalado en ningún micrófono.");
        return Ok(());
    }
    for guid in guids {
        restore(guid)?;
    }
    let last = installed()?.is_empty();
    if last {
        // Ningún micrófono lo usa: fuera el registro del efecto.
        let _ = LOCAL_MACHINE.remove_tree(clsid_key());
        let _ = LOCAL_MACHINE.remove_tree(apo_key());
    }
    sys::restart_audio()?;
    if last {
        remove_old_dlls(None);
        let _ = LOCAL_MACHINE.remove_tree(ids::SETTINGS_KEY);
        let _ = LOCAL_MACHINE.remove_tree(r"SOFTWARE\Mixer");
    }
    println!("Listo: el micrófono quedó como estaba.");
    Ok(())
}

/// Deja `FxProperties` como estaba antes de instalar.
fn restore(guid: &str) -> Res<()> {
    let path = format!(r"{}\{guid}", backup_root());
    let backup = LOCAL_MACHINE
        .open(&path)
        .map_err(|_| "Mixer Voz no está instalado en ese micrófono".to_string())?;
    let fx = LOCAL_MACHINE
        .options()
        .access(KEY_QUERY_VALUE | KEY_SET_VALUE)
        .open(fx_path(guid))
        .map_err(|e| format!("no se pudo abrir FxProperties del micrófono: {e}"))?;
    let values = backup.values().map_err(|e| e.to_string())?;
    for (name, value) in values {
        if name == ABSENT {
            for absent in backup.get_multi_string(ABSENT).unwrap_or_default() {
                let _ = fx.remove_value(&absent);
            }
        } else {
            fx.set_value(&name, &value)
                .map_err(|e| format!("no se pudo restaurar {name}: {e}"))?;
        }
    }
    LOCAL_MACHINE
        .remove_tree(&path)
        .map_err(|e| format!("no se pudo borrar el respaldo: {e}"))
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

fn current_cutoff() -> u32 {
    LOCAL_MACHINE
        .open(ids::SETTINGS_KEY)
        .and_then(|k| k.get_u32(ids::CUTOFF_VALUE))
        .map_or(ids::DEFAULT_CUTOFF_HZ, ids::clamp_cutoff)
}

fn set_cutoff(arg: &str) -> Res<()> {
    let hz: u32 = arg
        .parse()
        .map_err(|_| "el corte debe ser un número de Hz")?;
    let hz = ids::clamp_cutoff(hz);
    LOCAL_MACHINE
        .create(ids::SETTINGS_KEY)
        .and_then(|k| k.set_u32(ids::CUTOFF_VALUE, hz))
        .map_err(|e| format!("hace falta una terminal de administrador ({e})"))?;
    println!("Corte a {hz} Hz. Se aplica cuando una app vuelva a abrir el micrófono.");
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
    fn el_nombre_de_la_dll_depende_del_contenido() {
        assert_ne!(fnv1a(b"a"), fnv1a(b"b"));
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
    }
}
