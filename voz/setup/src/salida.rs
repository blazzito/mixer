//! Mejorar sonido: instalar o quitar el efecto "Mixer Sonido" en una
//! salida (auriculares, altavoces). Va en el hueco del efecto de punto
//! final (EFX), que procesa todo lo que suena por la salida ya mezclado y
//! suele estar libre: no se tocan los efectos del fabricante ni las
//! mejoras de Windows, que van en otros huecos.

use std::time::Duration;

use voz_dsp::{SoundSettings, ids};
use windows_registry::{Key, LOCAL_MACHINE};

use super::{
    KEY_QUERY_VALUE, KEY_SET_VALUE, NOT_LOADED_OUTPUT, Res, VENDOR_EFFECT_OUTPUT, back_up,
    copy_dll, open_values, put_back, register, remove_old_dlls, sys,
};

const RENDER: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render";
/// Así empiezan los ids de salida que usa Windows (y Mixer).
pub const ENDPOINT_PREFIX: &str = "{0.0.0.00000000}.";
/// PKEY_FX_EndpointEffectClsid: el efecto de punto final (Windows 8.1+).
const FX_ENDPOINT: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},7";
/// PKEY_CompositeFX_EndpointEffectClsid: su lista (Windows 10+).
const FX_COMPOSITE_ENDPOINT: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},15";
/// PKEY_EFX_ProcessingModes_Supported_For_Streaming: los modos en que el
/// efecto de punto final actúa. Sin esto Windows no lo carga.
const EFX_MODES: &str = "{d3993a3f-99c2-4402-b5ec-a92a0367664b},7";
/// AUDIO_SIGNALPROCESSINGMODE_DEFAULT. Sin "raw": quien pide la salida en
/// crudo la recibe sin efectos.
const MODE_DEFAULT: &str = "{C18E2F7E-933D-4965-B7D1-1EEF228D2AF3}";
/// PKEY_AudioEndpoint_Disable_SysFx: 1 = mejoras de audio apagadas.
const DISABLE_SYSFX: &str = "{1da5d803-d492-4edd-8c23-e0c0ffee7f0e},5";

/// Acepta `{0.0.0.00000000}.{guid}` o `{guid}`; devuelve `{guid}` en minúsculas.
pub fn output_guid(arg: &str) -> Res<String> {
    let bare = arg.strip_prefix(ENDPOINT_PREFIX).unwrap_or(arg);
    match ids::mic_guid(bare) {
        Some(guid) if guid.len() == bare.len() => Ok(guid),
        _ => Err("la salida debe ser un id como los de `salidas`".into()),
    }
}

fn endpoint_path(guid: &str) -> String {
    format!(r"{RENDER}\{guid}")
}

fn fx_path(guid: &str) -> String {
    format!(r"{RENDER}\{guid}\FxProperties")
}

fn backup_root() -> String {
    format!(r"{}\Respaldo", ids::SOUND_KEY)
}

fn backup_path(guid: &str) -> String {
    format!(r"{}\{guid}", backup_root())
}

fn is_ours(fx: &Key, slot: &str) -> bool {
    super::holds_only(fx, slot, ids::SOUND_CLSID)
}

/// Salidas con respaldo (= con el efecto puesto).
pub fn installed() -> Res<Vec<String>> {
    match LOCAL_MACHINE.open(backup_root()) {
        Ok(root) => Ok(root.keys().map_err(|e| e.to_string())?.collect()),
        Err(_) => Ok(Vec::new()),
    }
}

pub fn list() -> Res<()> {
    let render = LOCAL_MACHINE
        .open(RENDER)
        .map_err(|e| format!("no se pudo leer la lista de salidas: {e}"))?;
    for guid in render.keys().map_err(|e| e.to_string())? {
        let Ok(endpoint) = render.open(&guid) else {
            continue;
        };
        if endpoint.get_u32("DeviceState").ok() != Some(1) {
            continue;
        }
        let props = endpoint.open("Properties").ok();
        let text = |name| props.as_ref().and_then(|p| p.get_string(name).ok());
        let name = text(super::PKEY_NAME).unwrap_or_default();
        let device = text(super::PKEY_INTERFACE).unwrap_or_default();
        let ours = endpoint
            .open("FxProperties")
            .is_ok_and(|fx| is_ours(&fx, FX_ENDPOINT) || is_ours(&fx, FX_COMPOSITE_ENDPOINT));
        let mark = if ours { "  [Mixer Sonido instalado]" } else { "" };
        println!("{name} ({device}){mark}\n  {ENDPOINT_PREFIX}{guid}");
    }
    Ok(())
}

/// Los ajustes de la salida en `Salidas\{guid}` (sin pisar los que ya
/// tenga), con permiso para que el motor de audio y Mixer cambien sus
/// valores. Ahí también anota el efecto que se cargó.
fn create_output_key(guid: &str) -> Res<()> {
    let fail = |e: windows::core::Error| format!("no se pudieron crear los ajustes: {e}");
    LOCAL_MACHINE.create(ids::OUTPUTS_KEY).map_err(fail)?;
    sys::let_users_set_values(ids::OUTPUTS_KEY)?;
    let path = ids::output_key(guid).ok_or("salida inválida")?;
    let key = LOCAL_MACHINE.create(path).map_err(fail)?;
    let mut failed = None;
    SoundSettings::default().write(|name, value| {
        if key.get_u32(name).is_err()
            && let Err(e) = key.set_u32(name, value)
        {
            failed = Some(fail(e));
        }
    });
    failed.map_or(Ok(()), Err)
}

/// Pone esos ajustes en la salida (crea su clave si falta).
pub fn write_settings(guid: &str, settings: &SoundSettings) -> Res<()> {
    create_output_key(guid)?;
    let path = ids::output_key(guid).ok_or("salida inválida")?;
    let key = LOCAL_MACHINE
        .create(path)
        .map_err(|e| format!("no se pudieron copiar los ajustes: {e}"))?;
    let mut failed = None;
    settings.write(|name, value| {
        if let Err(e) = key.set_u32(name, value) {
            failed = Some(format!("no se pudieron copiar los ajustes: {e}"));
        }
    });
    failed.map_or(Ok(()), Err)
}

/// ¿Está conectada la salida? (DEVICE_STATE_ACTIVE)
pub fn is_active(guid: &str) -> bool {
    LOCAL_MACHINE
        .open(endpoint_path(guid))
        .is_ok_and(|k| k.get_u32("DeviceState").ok() == Some(1))
}

pub fn has_backup(guid: &str) -> bool {
    LOCAL_MACHINE.open(backup_path(guid)).is_ok()
}

/// Olvida los ajustes y el respaldo de una salida que ya no existe en
/// Windows. Si existe, no se toca.
pub fn forget(guid: &str) {
    if LOCAL_MACHINE.open(endpoint_path(guid)).is_ok() {
        return;
    }
    let _ = LOCAL_MACHINE.remove_tree(backup_path(guid));
    if let Some(key) = ids::output_key(guid) {
        let _ = LOCAL_MACHINE.remove_tree(key);
    }
}

/// Los ajustes de la salida como los verá el efecto.
pub fn read_settings(guid: &str) -> SoundSettings {
    match ids::output_key(guid).and_then(|p| LOCAL_MACHINE.open(p).ok()) {
        Some(key) => SoundSettings::read(|name| key.get_u32(name).ok()),
        None => SoundSettings::default(),
    }
}

/// Cambia un ajuste de una salida. No hace falta administrador: es lo
/// mismo que hará Mixer. Se aplica en vivo.
pub fn set_value(guid: &str, name: &str, value: &str) -> Res<()> {
    let mut names = Vec::new();
    SoundSettings::default().write(|n, _| names.push(n.to_string()));
    let name = names
        .iter()
        .find(|n| n.eq_ignore_ascii_case(name))
        .ok_or(super::USAGE)?;
    let value: u32 = match value.parse::<u32>() {
        Ok(v) => v,
        Err(_) => value
            .parse::<i32>()
            .map(|v| v as u32)
            .map_err(|_| "el valor debe ser un número")?,
    };
    let path = ids::output_key(guid).ok_or("salida inválida")?;
    LOCAL_MACHINE
        .options()
        .access(KEY_QUERY_VALUE | KEY_SET_VALUE)
        .open(path)
        .and_then(|key| key.set_u32(name, value))
        .map_err(|e| format!("Mixer Sonido no está instalado en esa salida ({e})"))?;
    println!("Ajustes: {:?}", read_settings(guid));
    Ok(())
}

pub fn install(guid: &str) -> Res<()> {
    LOCAL_MACHINE
        .open(endpoint_path(guid))
        .map_err(|_| "no existe esa salida (mira `salidas`)".to_string())?;
    if let Ok(fx) = LOCAL_MACHINE.open(fx_path(guid)) {
        for slot in [FX_ENDPOINT, FX_COMPOSITE_ENDPOINT] {
            if fx.get_value(slot).is_ok() && !is_ours(&fx, slot) {
                println!("Esta salida ya tiene un efecto de punto final de otro programa.");
                return Err(VENDOR_EFFECT_OUTPUT.into());
            }
        }
    }
    LOCAL_MACHINE
        .create(ids::SOUND_KEY)
        .map_err(|e| format!("hace falta una terminal de administrador ({e})"))?;
    create_output_key(guid)?;

    let fx = LOCAL_MACHINE
        .options()
        .access(KEY_QUERY_VALUE | KEY_SET_VALUE)
        .create()
        .open(fx_path(guid))
        .map_err(|e| format!("no se pudo abrir FxProperties de la salida: {e}"))?;
    back_up(
        &backup_path(guid),
        &fx,
        &[FX_ENDPOINT, FX_COMPOSITE_ENDPOINT, EFX_MODES, DISABLE_SYSFX],
    )?;

    let dll = copy_dll()?;
    register(&dll)?;
    let write = |e| format!("no se pudo escribir en FxProperties: {e}");
    let effects_off = fx.get_u32(DISABLE_SYSFX).is_ok_and(|v| v != 0);
    let mut loaded = false;
    for step in 1..=3 {
        let (label, written) = match step {
            1 => (
                "forma moderna",
                fx.set_string(FX_ENDPOINT, ids::SOUND_CLSID)
                    .and_then(|()| fx.set_multi_string(EFX_MODES, &[MODE_DEFAULT])),
            ),
            2 if !effects_off => continue,
            2 => {
                println!("Las mejoras de audio están apagadas en esta salida: las enciendo.");
                ("forma moderna con las mejoras encendidas", fx.set_u32(DISABLE_SYSFX, 0))
            }
            _ => (
                "lista compuesta",
                fx.set_multi_string(FX_COMPOSITE_ENDPOINT, &[ids::SOUND_CLSID]),
            ),
        };
        written.map_err(write)?;
        println!("Probando la {label}…");
        // Desde antes de reiniciar: si algo ya suena por la salida, Windows
        // carga el efecto en cuanto vuelve el audio, antes de comprobar.
        let since = ids::now_secs();
        sys::restart_audio()?;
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
        super::remove_both(&[], &[guid.to_string()])?;
        return Err(NOT_LOADED_OUTPUT.into());
    }
    remove_old_dlls(Some(&dll));
    println!("✔ Windows cargó Mixer Sonido en la salida.");
    println!("  Ajustes: {:?}", read_settings(guid));
    Ok(())
}

/// Abre la salida un momento (suena silencio) y mira si el efecto se
/// preparó en ella desde `since`: lo anota al hacerlo ([`ids::LOADED_VALUE`]).
/// El efecto de punto final es uno por salida y sigue preparado mientras
/// algo suene, así que puede haberlo anotado antes de abrirla aquí.
pub fn probe(guid: &str, since: u64) -> Res<bool> {
    println!("Comprobando: abro la salida un momento (en silencio)…");
    let id = format!("{ENDPOINT_PREFIX}{guid}");
    let key = ids::output_key(guid).ok_or("salida inválida")?;
    sys::with_endpoint_open(&id, Duration::from_secs(10), || {
        LOCAL_MACHINE
            .open(&key)
            .and_then(|k| k.get_u64(ids::LOADED_VALUE))
            .is_ok_and(|t| t >= since)
    })
}

/// Desde la instalación (la clave se crea al instalar): un efecto de punto
/// final ya preparado no se vuelve a preparar al abrir la salida.
pub fn probe_command(guid: &str) -> Res<()> {
    if probe(guid, 0)? {
        println!("✔ Mixer Sonido está funcionando en esa salida.");
    } else {
        println!("✘ Mixer Sonido no está cargado en esa salida.");
    }
    Ok(())
}

/// Deja la salida como estaba antes de instalar y olvida sus ajustes.
/// Si la salida ya no existe (se quitó su driver), solo se olvida.
pub fn restore(guid: &str) -> Res<()> {
    let path = backup_path(guid);
    let gone = LOCAL_MACHINE.open(endpoint_path(guid)).is_err();
    let result = (|| {
        let backup = LOCAL_MACHINE
            .open(&path)
            .map_err(|_| "Mixer Sonido no está instalado en esa salida".to_string())?;
        let fx = open_values(&fx_path(guid))
            .map_err(|e| format!("no se pudo abrir FxProperties de la salida: {e}"))?;
        put_back(&backup, &fx)
    })();
    match result {
        Ok(()) => {}
        Err(_) if gone => {}
        Err(e) => return Err(e),
    }
    let _ = LOCAL_MACHINE.remove_tree(&path);
    if let Some(key) = ids::output_key(guid) {
        let _ = LOCAL_MACHINE.remove_tree(key);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_de_salida() {
        let guid = "{B2157144-bcaf-4a0c-83fd-931251a5f68d}";
        let want = "{b2157144-bcaf-4a0c-83fd-931251a5f68d}";
        assert_eq!(output_guid(guid).unwrap(), want);
        assert_eq!(output_guid(&format!("{ENDPOINT_PREFIX}{guid}")).unwrap(), want);
        for bad in [
            "",
            "{0.0.1.00000000}.{b2157144-bcaf-4a0c-83fd-931251a5f68d}",
            r"..\{b2157144-bcaf-4a0c-83fd-931251a5f68d}",
            "{b2157144-bcaf-4a0c-83fd-931251a5f68}",
        ] {
            assert!(output_guid(bad).is_err(), "{bad}");
        }
    }
}
