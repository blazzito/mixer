//! `arreglar`: deja los efectos como deben estar, todo con un solo permiso
//! de administrador. Mixer lo pide cuando:
//!
//! - trae una versión más nueva del efecto que la instalada;
//! - Windows o un driver quitó el efecto de un dispositivo;
//! - Windows volvió a crear un dispositivo con otro código: el efecto pasa
//!   al nuevo con los ajustes del viejo.
//!
//! Los argumentos van de tres en tres: `voz <nuevo> <viejo|->`,
//! `sonido <nuevo> <viejo|->`, `olvidar-voz <viejo> -` y
//! `olvidar-sonido <viejo> -`. Solo se aceptan GUID válidos.

use std::path::PathBuf;

use voz_dsp::ids;
use windows_registry::LOCAL_MACHINE;

use super::{
    NOT_LOADED, Res, USAGE, VENDOR_EFFECT, VENDOR_EFFECT_OUTPUT, backup_path, clsid_key, copy_dll,
    create_settings, endpoint_guid, endpoint_path, installed, probe, read_settings, register,
    register_version, remove_old_dlls, salida, sys,
};

#[derive(Debug, PartialEq, Eq)]
enum Task {
    Voice { new: String, old: Option<String> },
    Sound { new: String, old: Option<String> },
    ForgetVoice(String),
    ForgetSound(String),
}

/// Todo se valida antes de empezar: con algo inválido no se toca nada.
fn parse(args: &[&str]) -> Res<Vec<Task>> {
    if !args.len().is_multiple_of(3) {
        return Err(USAGE.into());
    }
    args.chunks(3)
        .map(|task| {
            let [kind, id, other] = task else {
                return Err(USAGE.into());
            };
            let old = (*other != "-").then_some(*other);
            Ok(match (*kind, old) {
                ("voz", _) => Task::Voice {
                    new: endpoint_guid(id)?,
                    old: old.map(endpoint_guid).transpose()?,
                },
                ("sonido", _) => Task::Sound {
                    new: salida::output_guid(id)?,
                    old: old.map(salida::output_guid).transpose()?,
                },
                ("olvidar-voz", None) => Task::ForgetVoice(endpoint_guid(id)?),
                ("olvidar-sonido", None) => Task::ForgetSound(salida::output_guid(id)?),
                _ => return Err(USAGE.into()),
            })
        })
        .collect()
}

pub fn run(args: &[&str]) -> Res<()> {
    let tasks = parse(args)?;
    let mut installs = 0;
    let mut first_error = None;
    for task in &tasks {
        // Se sigue aunque uno falle: los demás no tienen la culpa.
        let result = match task {
            Task::Voice { new, old } => {
                installs += 1;
                fix_voice(new, old.as_deref())
            }
            Task::Sound { new, old } => {
                installs += 1;
                fix_sound(new, old.as_deref())
            }
            Task::ForgetVoice(old) => {
                forget_voice(old);
                Ok(())
            }
            Task::ForgetSound(old) => {
                salida::forget(old);
                Ok(())
            }
        };
        if let Err(e) = result {
            println!("  {e}");
            first_error.get_or_insert(e);
        }
    }
    // Instalar ya pone la DLL de este ayudante; si no hubo nada que
    // instalar (o falló), se actualiza aparte.
    if installs == 0 || first_error.is_some() {
        update()?;
    }
    first_error.map_or(Ok(()), Err)
}

fn fix_voice(new: &str, old: Option<&str>) -> Res<()> {
    let settings = read_settings(old.unwrap_or(new));
    if old.is_some() {
        write_voice(new, &settings)?;
    }
    match super::install(new) {
        Ok(()) => {
            if let Some(old) = old {
                forget_voice(old);
            }
            Ok(())
        }
        Err(e) => {
            if old.is_some() {
                // Los del viejo siguen donde estaban; en el nuevo no queda nada.
                if LOCAL_MACHINE.open(backup_path(new)).is_err()
                    && let Some(key) = ids::mic_key(new)
                {
                    let _ = LOCAL_MACHINE.remove_tree(key);
                }
            } else if e != VENDOR_EFFECT {
                // Al fallar se quita todo: los ajustes se conservan por si el
                // usuario lo vuelve a instalar.
                let _ = write_voice(new, &settings);
            }
            Err(e)
        }
    }
}

fn write_voice(guid: &str, settings: &voz_dsp::Settings) -> Res<()> {
    create_settings(guid)?;
    let path = ids::mic_key(guid).ok_or("micrófono inválido")?;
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

/// Olvida los ajustes y el respaldo de un micrófono que ya no existe en
/// Windows. Si existe, no se toca: ahí el efecto se quita con `quitar`.
fn forget_voice(guid: &str) {
    if LOCAL_MACHINE.open(endpoint_path(guid)).is_ok() {
        return;
    }
    let _ = LOCAL_MACHINE.remove_tree(backup_path(guid));
    if let Some(key) = ids::mic_key(guid) {
        let _ = LOCAL_MACHINE.remove_tree(key);
    }
}

fn fix_sound(new: &str, old: Option<&str>) -> Res<()> {
    let settings = salida::read_settings(old.unwrap_or(new));
    if old.is_some() {
        salida::write_settings(new, &settings)?;
    }
    match salida::install(new) {
        Ok(()) => {
            if let Some(old) = old {
                salida::forget(old);
            }
            Ok(())
        }
        Err(e) => {
            if old.is_some() {
                if !salida::has_backup(new)
                    && let Some(key) = ids::output_key(new)
                {
                    let _ = LOCAL_MACHINE.remove_tree(key);
                }
            } else if e != VENDOR_EFFECT_OUTPUT {
                let _ = salida::write_settings(new, &settings);
            }
            Err(e)
        }
    }
}

/// Cambia la DLL instalada por la de este ayudante en los dispositivos que
/// ya tienen el efecto. Si Windows no la carga, vuelve la de antes.
fn update() -> Res<()> {
    let outputs = salida::installed()?;
    let mics = installed()?;
    if mics.is_empty() && outputs.is_empty() {
        return Ok(());
    }
    let before = registered_dll();
    let version = LOCAL_MACHINE
        .open(clsid_key(ids::APO_CLSID))
        .and_then(|k| k.get_u32(ids::VERSION_VALUE))
        .unwrap_or(0);
    if version >= ids::EFFECT_VERSION && before.as_ref().is_some_and(|b| b.exists()) {
        return Ok(());
    }
    let dll = copy_dll()?;
    register(&dll)?;
    let since = ids::now_secs();
    sys::restart_audio()?;
    let loaded = check_one(&mics, &outputs, since);
    if loaded == Some(false) {
        if let Some(before) = before.filter(|b| b.exists()) {
            register_version(&before, version)?;
            sys::restart_audio()?;
        }
        return Err(NOT_LOADED.into());
    }
    remove_old_dlls(Some(&dll));
    println!("✔ Efectos actualizados.");
    Ok(())
}

/// ¿Carga Windows el efecto en algún dispositivo conectado que lo tenga
/// puesto? `None` si no hay ninguno con qué comprobarlo.
fn check_one(mics: &[String], outputs: &[String], since: u64) -> Option<bool> {
    if let Some(output) = outputs.iter().find(|g| salida::is_active(g)) {
        return Some(salida::probe(output, since).unwrap_or(false));
    }
    let mic = mics.iter().find(|g| super::is_active(g))?;
    Some(probe(mic, since).unwrap_or(false))
}

fn registered_dll() -> Option<PathBuf> {
    LOCAL_MACHINE
        .open(format!(r"{}\InprocServer32", clsid_key(ids::APO_CLSID)))
        .and_then(|k| k.get_string(""))
        .ok()
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "{b2157144-bcaf-4a0c-83fd-931251a5f68d}";
    const B: &str = "{1d09c9d1-327a-41c1-9615-b9a946945026}";

    #[test]
    fn tareas_de_tres_en_tres() {
        assert_eq!(parse(&[]).unwrap(), Vec::new());
        assert_eq!(
            parse(&["voz", A, B, "sonido", B, "-", "olvidar-sonido", A, "-"]).unwrap(),
            vec![
                Task::Voice {
                    new: A.into(),
                    old: Some(B.into())
                },
                Task::Sound {
                    new: B.into(),
                    old: None
                },
                Task::ForgetSound(A.into()),
            ]
        );
        for bad in [
            &["voz", A][..],
            &["voz", "x", "-"],
            &["voz", A, r"..\x"],
            &["otro", A, "-"],
            &["olvidar-voz", A, B],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
