//! Salud de los efectos (Mejorar voz y Mejorar sonido): si la versión
//! instalada es vieja, si Windows quitó alguno o si un dispositivo volvió con
//! otro código. Aquí solo se mira el registro; lo arregla el ayudante
//! (`arreglar`), con un solo permiso de administrador para todo.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use voz_dsp::ids;
use windows_registry::LOCAL_MACHINE;

use crate::audio::devices::DeviceInfo;
use crate::{sound, voz};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Feature {
    Voice,
    Sound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    /// Windows o un driver lo quitó del dispositivo.
    Removed,
    /// Windows volvió a crear el dispositivo: el efecto quedó en el viejo.
    Moved,
}

/// Un dispositivo conectado que perdió su efecto.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Lost {
    pub feature: Feature,
    pub reason: Reason,
    pub id: String,
    pub name: String,
    /// El código de antes (con `Moved`).
    #[serde(skip)]
    old: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    pub lost: Vec<Lost>,
    /// El efecto instalado es de una versión anterior.
    pub outdated: bool,
    /// Ajustes de dispositivos que ya tienen sucesor: se limpian al arreglar.
    #[serde(skip)]
    leftovers: Vec<(Feature, String)>,
}

impl Feature {
    fn installed(self, id: &str) -> bool {
        match self {
            Self::Voice => voz::installed(id),
            Self::Sound => sound::installed(id),
        }
    }

    fn settings_key(self, id: &str) -> Option<String> {
        match self {
            Self::Voice => ids::mic_key(id),
            Self::Sound => ids::output_key(id),
        }
    }

    /// El ayudante lo instaló ahí y nadie lo ha quitado desde Mixer: están
    /// sus ajustes y la copia de lo que había antes.
    fn was_installed(self, id: &str) -> bool {
        let root = match self {
            Self::Voice => ids::SETTINGS_KEY,
            Self::Sound => ids::SOUND_KEY,
        };
        let exists = |path: String| LOCAL_MACHINE.open(path).is_ok();
        self.settings_key(id).is_some_and(exists)
            && ids::mic_guid(id).is_some_and(|guid| exists(format!(r"{root}\Respaldo\{guid}")))
    }
}

/// Versión del efecto registrada en Windows; `None` si no hay ninguno.
fn installed_version() -> Option<u32> {
    let clsid = |id: &str| LOCAL_MACHINE.open(format!(r"SOFTWARE\Classes\CLSID\{id}"));
    let key = clsid(ids::APO_CLSID).ok()?;
    Some(key.get_u32(ids::VERSION_VALUE).unwrap_or_else(|_| {
        // Antes de Mixer 0.9 no se anotaba: si está Mejorar sonido es la 1;
        // si no, es de cuando solo había Mejorar voz.
        u32::from(clsid(ids::SOUND_CLSID).is_ok())
    }))
}

/// Mira los dispositivos conectados. `replaced`: códigos viejos → nuevos de
/// los aparatos que Windows volvió a crear (en minúsculas).
pub fn check(
    outputs: &[DeviceInfo],
    inputs: &[DeviceInfo],
    replaced: &BTreeMap<String, String>,
) -> Health {
    if voz::setup_exe().is_none() {
        return Health::default();
    }
    let mut health = find_lost(
        outputs,
        inputs,
        replaced,
        Feature::installed,
        Feature::was_installed,
    );
    health.outdated = installed_version().is_some_and(|v| v < ids::EFFECT_VERSION);
    health
}

fn find_lost(
    outputs: &[DeviceInfo],
    inputs: &[DeviceInfo],
    replaced: &BTreeMap<String, String>,
    installed: impl Fn(Feature, &str) -> bool,
    was_installed: impl Fn(Feature, &str) -> bool,
) -> Health {
    let mut health = Health::default();
    let devices = outputs
        .iter()
        .map(|d| (Feature::Sound, d))
        .chain(inputs.iter().map(|d| (Feature::Voice, d)));
    for (feature, device) in devices {
        let mut olds = replaced
            .iter()
            .filter(|(_, new)| new.eq_ignore_ascii_case(&device.id))
            .map(|(old, _)| old.clone())
            .filter(|old| was_installed(feature, old));
        if !installed(feature, &device.id) {
            let old = if was_installed(feature, &device.id) {
                Some(None)
            } else {
                olds.next().map(Some)
            };
            if let Some(old) = old {
                health.lost.push(Lost {
                    feature,
                    reason: if old.is_some() {
                        Reason::Moved
                    } else {
                        Reason::Removed
                    },
                    id: device.id.clone(),
                    name: device.name.clone(),
                    old,
                });
            }
        }
        health.leftovers.extend(olds.map(|old| (feature, old)));
    }
    health
}

impl Health {
    pub fn needs_fix(&self) -> bool {
        self.outdated || !self.lost.is_empty()
    }

    /// Identifica cada problema, para no repetir un aviso ya descartado.
    pub fn signatures(&self) -> Vec<String> {
        let version = self
            .outdated
            .then(|| format!("version:{}", ids::EFFECT_VERSION));
        self.lost
            .iter()
            .map(|l| {
                let feature = match l.feature {
                    Feature::Voice => "voz",
                    Feature::Sound => "sonido",
                };
                format!("{feature}:{}", l.id.to_lowercase())
            })
            .chain(version)
            .collect()
    }

    /// Argumentos del ayudante. Solo GUID validados llegan a la línea de
    /// órdenes.
    pub fn fix_args(&self) -> String {
        let mut args = String::from("arreglar");
        for lost in &self.lost {
            let Some(new) = ids::mic_guid(&lost.id) else {
                continue;
            };
            let old = lost
                .old
                .as_deref()
                .and_then(ids::mic_guid)
                .unwrap_or_else(|| "-".into());
            let kind = match lost.feature {
                Feature::Voice => "voz",
                Feature::Sound => "sonido",
            };
            args.push_str(&format!(" {kind} {new} {old}"));
        }
        for (feature, old) in &self.leftovers {
            let Some(old) = ids::mic_guid(old) else {
                continue;
            };
            let kind = match feature {
                Feature::Voice => "olvidar-voz",
                Feature::Sound => "olvidar-sonido",
            };
            args.push_str(&format!(" {kind} {old} -"));
        }
        args
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::devices::DeviceKind;

    const OLD: &str = "{0.0.0.00000000}.{1d09c9d1-327a-41c1-9615-b9a946945026}";
    const NEW: &str = "{0.0.0.00000000}.{4A384585-6241-4368-89ad-dc7e530710e1}";

    fn device(id: &str) -> DeviceInfo {
        DeviceInfo {
            id: id.into(),
            name: "Auriculares".into(),
            kind: DeviceKind::Headphones,
            hardware: None,
        }
    }

    fn check(installed: &[&str], was: &[&str]) -> Health {
        let has = |list: &[&str], id: &str| list.iter().any(|i| i.eq_ignore_ascii_case(id));
        let replaced = BTreeMap::from([(OLD.to_lowercase(), NEW.to_lowercase())]);
        find_lost(
            &[device(NEW)],
            &[],
            &replaced,
            |_, id| has(installed, id),
            |_, id| has(was, id),
        )
    }

    #[test]
    fn moved_removed_and_healthy() {
        let moved = check(&[], &[OLD]);
        assert_eq!(moved.lost[0].reason, Reason::Moved);
        assert_eq!(
            moved.fix_args(),
            "arreglar sonido {4a384585-6241-4368-89ad-dc7e530710e1} \
             {1d09c9d1-327a-41c1-9615-b9a946945026}"
        );

        let removed = check(&[], &[NEW]);
        assert_eq!(removed.lost[0].reason, Reason::Removed);
        assert!(removed.fix_args().ends_with(" -"));

        // Ya puesto en el nuevo: no avisa, pero limpia el viejo al arreglar.
        let fine = check(&[NEW], &[NEW, OLD]);
        assert!(!fine.needs_fix());
        assert_eq!(
            fine.fix_args(),
            "arreglar olvidar-sonido {1d09c9d1-327a-41c1-9615-b9a946945026} -"
        );
        assert!(!check(&[], &[]).needs_fix());
    }

    #[test]
    fn only_guids_reach_the_helper() {
        let mut health = check(&[], &[NEW]);
        health.lost[0].id = "\" & calc".into();
        assert_eq!(health.fix_args(), "arreglar");
    }
}
