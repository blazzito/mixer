//! Aviso al conectar o desconectar un dispositivo: qué cambió y por dónde
//! sigue el sonido. Aquí solo se comparan dos fotos del estado (antes y
//! después); cuándo se toman y cuándo se muestra lo decide el motor.

use std::time::{Duration, Instant};

use serde::Serialize;

use crate::audio::devices::{DeviceInfo, DeviceKind};

/// Unos auriculares llegan como varios dispositivos y Windows cambia el
/// predeterminado un momento después: se espera a que todo se asiente.
pub const SETTLE: Duration = Duration::from_millis(1500);
/// Si desaparecen todos a la vez, suele ser el audio de Windows
/// reiniciándose: se le da este tiempo para volver.
pub const RESTART_GRACE: Duration = Duration::from_secs(10);

/// Dispositivos y destinos en un momento dado.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub outputs: Vec<DeviceInfo>,
    pub inputs: Vec<DeviceInfo>,
    /// Ids deshabilitados en Windows (salidas y micrófonos).
    pub disabled: Vec<String>,
    /// Por dónde suena cada canal (y lo que no tiene canal): clave y salida.
    pub routes: Vec<(String, Option<String>)>,
    pub mic: Option<String>,
}

/// Un cambio en curso, hasta que se asiente.
pub struct Change {
    pub before: Snapshot,
    pub since: Instant,
    pub due: Instant,
}

/// Lo que muestra el aviso. Los nombres son texto de Windows: la interfaz los
/// pinta como texto.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DeviceOsd {
    pub connected: bool,
    pub name: String,
    pub device: DeviceKind,
    /// Otros aparatos que cambiaron a la vez.
    pub more: usize,
    /// Nuevas salidas, si el sonido cambió de sitio (vacía: no queda ninguna).
    pub sound: Option<Vec<String>>,
    /// Micrófono nuevo, si cambió (vacía: no queda ninguno).
    pub mic: Option<Vec<String>>,
    pub light: bool,
}

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn has(list: &[DeviceInfo], id: &str) -> bool {
    list.iter().any(|d| same(&d.id, id))
}

impl Snapshot {
    /// ¿Los mismos dispositivos conectados? (el orden no importa)
    pub fn same_devices(&self, other: &Self) -> bool {
        let equal = |a: &[DeviceInfo], b: &[DeviceInfo]| {
            a.len() == b.len() && a.iter().all(|d| has(b, &d.id))
        };
        equal(&self.outputs, &other.outputs) && equal(&self.inputs, &other.inputs)
    }

    pub fn is_empty(&self) -> bool {
        self.outputs.is_empty() && self.inputs.is_empty()
    }

    /// Conectados aquí que no están en `other`, sin contar los que el usuario
    /// habilitó o deshabilitó (eso no es enchufar ni desenchufar) ni los que
    /// Windows volvió a crear con otro código.
    fn missing_in<'a>(&'a self, other: &Self) -> Vec<&'a DeviceInfo> {
        let pick = |mine: &'a [DeviceInfo], theirs: &[DeviceInfo]| {
            mine.iter()
                .filter(|d| !has(theirs, &d.id))
                .filter(|d| !other.disabled.iter().any(|id| same(id, &d.id)))
                .filter(|d| {
                    !theirs
                        .iter()
                        .any(|t| t.name == d.name && t.kind == d.kind && !has(mine, &t.id))
                })
                .collect::<Vec<_>>()
        };
        // Las salidas primero: son las que dan nombre al aviso.
        let mut found = pick(&self.outputs, &other.outputs);
        found.extend(pick(&self.inputs, &other.inputs));
        found
    }
}

/// "Auriculares (ROG PELTA)" y "Micrófono (ROG PELTA)" son el mismo aparato.
fn appliance(name: &str) -> &str {
    name.split_once('(')
        .map(|(_, inner)| inner.trim_end_matches(')').trim())
        .filter(|inner| !inner.is_empty())
        .unwrap_or(name)
}

fn name_of(list: &[DeviceInfo], id: &str) -> Option<String> {
    list.iter()
        .find(|d| same(&d.id, id))
        .map(|d| d.name.clone())
}

fn differ(a: Option<&String>, b: Option<&String>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => !same(a, b),
        (None, None) => false,
        _ => true,
    }
}

/// El aviso que corresponde a pasar de `before` a `now`; `None` si ningún
/// aparato se conectó ni se desconectó de verdad.
pub fn compare(before: &Snapshot, now: &Snapshot, light: bool) -> Option<DeviceOsd> {
    let arrived = now.missing_in(before);
    let connected = !arrived.is_empty();
    let changed = if connected {
        arrived
    } else {
        before.missing_in(now)
    };
    let first = *changed.first()?;
    let mut appliances: Vec<&str> = changed.iter().map(|d| appliance(&d.name)).collect();
    appliances.sort_unstable();
    appliances.dedup();

    let mut moved = false;
    let mut sound: Vec<String> = Vec::new();
    for (key, output) in &now.routes {
        let Some((_, old)) = before.routes.iter().find(|(k, _)| k == key) else {
            continue;
        };
        if !differ(old.as_ref(), output.as_ref()) {
            continue;
        }
        moved = true;
        if let Some(name) = output.as_ref().and_then(|id| name_of(&now.outputs, id))
            && !sound.contains(&name)
        {
            sound.push(name);
        }
    }
    let mic = differ(before.mic.as_ref(), now.mic.as_ref()).then(|| {
        now.mic
            .as_ref()
            .and_then(|id| name_of(&now.inputs, id))
            .into_iter()
            .collect()
    });
    Some(DeviceOsd {
        connected,
        name: first.name.clone(),
        device: first.kind,
        more: appliances.len() - 1,
        sound: moved.then_some(sound),
        mic,
        light,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str, name: &str, kind: DeviceKind) -> DeviceInfo {
        DeviceInfo {
            id: id.into(),
            name: name.into(),
            kind,
            hardware: None,
        }
    }

    fn rog() -> DeviceInfo {
        device("rog", "Auriculares (ROG PELTA)", DeviceKind::Headphones)
    }

    fn monitor() -> DeviceInfo {
        device("tv", "DGVIEW304", DeviceKind::Display)
    }

    fn rog_mic() -> DeviceInfo {
        device("rogmic", "Micrófono (ROG PELTA)", DeviceKind::Microphone)
    }

    fn fifine() -> DeviceInfo {
        device("fifine", "Micrófono (fifine)", DeviceKind::Microphone)
    }

    fn with_headset() -> Snapshot {
        Snapshot {
            outputs: vec![rog(), monitor()],
            inputs: vec![rog_mic(), fifine()],
            disabled: Vec::new(),
            routes: vec![
                (String::new(), Some("rog".into())),
                ("game".into(), Some("rog".into())),
                ("chat".into(), Some("tv".into())),
            ],
            mic: Some("rogmic".into()),
        }
    }

    fn without_headset() -> Snapshot {
        Snapshot {
            outputs: vec![monitor()],
            inputs: vec![fifine()],
            disabled: Vec::new(),
            routes: vec![
                (String::new(), Some("tv".into())),
                ("game".into(), Some("tv".into())),
                ("chat".into(), Some("tv".into())),
            ],
            mic: Some("fifine".into()),
        }
    }

    #[test]
    fn unplugging_a_headset_is_one_notice() {
        let notice = compare(&with_headset(), &without_headset(), false).unwrap();
        assert!(!notice.connected);
        assert_eq!(notice.name, "Auriculares (ROG PELTA)");
        assert_eq!(notice.more, 0, "su micrófono es el mismo aparato");
        assert_eq!(notice.sound, Some(vec!["DGVIEW304".to_owned()]));
        assert_eq!(notice.mic, Some(vec!["Micrófono (fifine)".to_owned()]));

        let back = compare(&without_headset(), &with_headset(), false).unwrap();
        assert!(back.connected);
        assert_eq!(back.sound, Some(vec!["Auriculares (ROG PELTA)".to_owned()]));
    }

    #[test]
    fn nothing_moves_or_nothing_left() {
        let mut after = with_headset();
        after.inputs.pop();
        let notice = compare(&with_headset(), &after, false).unwrap();
        assert_eq!(notice.name, "Micrófono (fifine)");
        assert_eq!((notice.sound, notice.mic), (None, None));

        let mut none = without_headset();
        none.outputs.clear();
        for route in &mut none.routes {
            route.1 = None;
        }
        let notice = compare(&without_headset(), &none, false).unwrap();
        assert_eq!(notice.sound, Some(Vec::new()));
    }

    #[test]
    fn user_changes_and_recreated_devices_are_silent() {
        // Deshabilitar y habilitar.
        let mut off = without_headset();
        off.disabled = vec!["ROG".into(), "rogmic".into()];
        assert_eq!(compare(&with_headset(), &off, false), None);
        assert_eq!(compare(&off, &with_headset(), false), None);
        // Mismo aparato con otro código.
        let mut renewed = with_headset();
        renewed.outputs[0].id = "rog2".into();
        assert_eq!(compare(&with_headset(), &renewed, false), None);
        // Solo cambió el predeterminado.
        let mut moved = with_headset();
        moved.mic = Some("fifine".into());
        assert_eq!(compare(&with_headset(), &moved, false), None);
        assert!(with_headset().same_devices(&moved));
    }
}
