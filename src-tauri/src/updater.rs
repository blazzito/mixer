//! Actualizaciones: lo único de Mixer que usa la red. Busca al pulsar
//! "Buscar actualizaciones…" y, si no se apaga en Configuración, una vez al
//! abrir Mixer. Nunca descarga nada sin que el usuario lo acepte.
//!
//! Lee `latest.json` de la última versión en GitHub Releases
//! (`plugins.updater.endpoints` en tauri.conf.json) y el plugin verifica la
//! firma del instalador con la clave pública de la config antes de
//! ejecutarlo. La interfaz no tiene permisos del plugin: solo recibe el
//! estado por eventos y confirma con el comando propio `install_update`.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::json;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::engine::{EngineHandle, Request};
use crate::logs;
use crate::tray::Tray;

/// Evento para la ventana con el estado de la búsqueda o la descarga.
pub const UPDATE_STATUS: &str = "update-status";

/// Sin respuesta en este tiempo, la búsqueda falla (portal cautivo, proxy…).
const CHECK_TIMEOUT: Duration = Duration::from_secs(20);
/// Límite para descargar el instalador (~2-3 MB).
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);

/// Esperas antes de cada intento al abrir Mixer. Al iniciar con Windows la
/// red puede tardar en estar lista.
const START_DELAYS: [Duration; 3] = [
    Duration::from_secs(5),
    Duration::from_secs(60),
    Duration::from_secs(300),
];

/// Qué está haciendo el actualizador.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Phase {
    #[default]
    Idle,
    /// Buscando solo, al abrir Mixer: solo avisa si hay versión nueva.
    Quiet,
    /// Algo que pidió el usuario: se le cuenta todo.
    Asked,
}

/// Qué hacer cuando el usuario pide buscar.
#[derive(Debug, PartialEq, Eq)]
enum Ask {
    Start,
    /// Ya se estaba buscando en silencio: vale ese resultado.
    Join,
    /// Ya hay una búsqueda o descarga a la vista.
    Busy,
}

impl Phase {
    fn ask(&mut self) -> Ask {
        match std::mem::replace(self, Self::Asked) {
            Self::Idle => Ask::Start,
            Self::Quiet => Ask::Join,
            Self::Asked => Ask::Busy,
        }
    }

    /// Empieza `next` solo si no había nada en curso.
    fn begin(&mut self, next: Self) -> bool {
        let idle = *self == Self::Idle;
        if idle {
            *self = next;
        }
        idle
    }
}

/// Actualización encontrada, a la espera de que el usuario la acepte.
#[derive(Default)]
pub struct Updates {
    pending: Mutex<Option<Update>>,
    phase: Mutex<Phase>,
    /// Ya se buscó al abrir (la interfaz puede recargarse).
    started: AtomicBool,
}

impl Updates {
    fn phase(&self) -> std::sync::MutexGuard<'_, Phase> {
        self.phase.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Termina lo que hubiera en curso y dice qué era.
    fn finish(&self) -> Phase {
        std::mem::take(&mut *self.phase())
    }

    fn set_pending(&self, update: Option<Update>) {
        if let Ok(mut pending) = self.pending.lock() {
            *pending = update;
        }
    }

    fn has_pending(&self) -> bool {
        self.pending.lock().is_ok_and(|p| p.is_some())
    }

    fn take_pending(&self) -> Option<Update> {
        self.pending.lock().ok().and_then(|mut p| p.take())
    }
}

fn emit(app: &AppHandle, payload: serde_json::Value) {
    let _ = app.emit_to("main", UPDATE_STATUS, payload);
}

/// Desde la bandeja: busca una versión nueva y avisa a la ventana.
pub fn check(app: &AppHandle) {
    let Some(updates) = app.try_state::<Updates>() else {
        return;
    };
    crate::tray::show_main(app);
    {
        // Se avisa con la fase tomada: el resultado de la búsqueda que ya
        // estuviera en curso no puede adelantarse a "Buscando…".
        let mut phase = updates.phase();
        let ask = phase.ask();
        if ask == Ask::Busy {
            return;
        }
        emit(app, json!({ "state": "checking" }));
        if ask == Ask::Join {
            return;
        }
    }
    // Lo encontrado en una búsqueda anterior ya no vale.
    updates.set_pending(None);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        search(&app).await;
    });
}

/// Al abrir Mixer: busca sin molestar. Solo se nota si hay versión nueva; si
/// no hay red, lo reintenta un par de veces y lo deja.
pub fn check_on_start(app: &AppHandle) {
    let Some(updates) = app.try_state::<Updates>() else {
        return;
    };
    if updates.started.swap(true, Ordering::AcqRel) {
        return;
    }
    let app = app.clone();
    // Un hilo propio, que casi siempre duerme y termina solo.
    std::thread::spawn(move || {
        for delay in START_DELAYS {
            std::thread::sleep(delay);
            // Se mira cada vez: pudo apagarse mientras esperaba.
            let enabled = app
                .try_state::<Tray>()
                .is_some_and(|tray| tray.settings().check_updates);
            let updates = app.state::<Updates>();
            if !enabled || updates.has_pending() || !updates.phase().begin(Phase::Quiet) {
                return;
            }
            if tauri::async_runtime::block_on(search(&app)) {
                return;
            }
        }
    });
}

/// Busca y avisa a la ventana según la fase en que termine. `false` si no se
/// pudo consultar.
async fn search(app: &AppHandle) -> bool {
    let result = match updater(app) {
        Ok(updater) => updater.check().await,
        Err(e) => Err(e),
    };
    let current = app.package_info().version.to_string();
    let updates = app.state::<Updates>();
    match result {
        Ok(Some(update)) => {
            let (version, notes) = (update.version.clone(), update.body.clone());
            // Se guarda antes de avisar: "Actualizar" ya la encuentra.
            updates.set_pending(Some(update));
            let quiet = updates.finish() == Phase::Quiet;
            emit(
                app,
                json!({
                    "state": "available",
                    "version": version,
                    "current": current,
                    "notes": notes,
                    "quiet": quiet,
                }),
            );
            true
        }
        Ok(None) => {
            if updates.finish() != Phase::Quiet {
                emit(app, json!({ "state": "upToDate", "current": current }));
            }
            true
        }
        Err(e) => {
            logs::warn(&format!("No se pudo buscar actualizaciones: {e}"));
            if updates.finish() != Phase::Quiet {
                emit(app, json!({ "state": "error", "action": "check" }));
            }
            false
        }
    }
}

/// Antes de lanzar el instalador (el plugin cierra Mixer con
/// `process::exit`, sin pasar por la salida normal): el motor guarda la
/// config pendiente y se quita el ícono de la bandeja para que no quede uno
/// fantasma junto al del Mixer nuevo.
fn updater(app: &AppHandle) -> tauri_plugin_updater::Result<tauri_plugin_updater::Updater> {
    let handle = app.clone();
    app.updater_builder()
        .timeout(CHECK_TIMEOUT)
        .on_before_exit(move || {
            // Bloquea este hilo del runtime hasta 3 s a propósito: hay que
            // guardar antes de salir. El motor nunca espera al hilo principal
            // ni a este, así que no hay bloqueo mutuo.
            if let Some(engine) = handle.try_state::<EngineHandle>() {
                let _ = engine.requester().request(Request::SaveNow);
            }
            if let Some(tray) = handle.try_state::<Tray>() {
                tray.set_visible(false);
            }
        })
        .build()
}

/// El usuario aceptó: descarga, verifica la firma e instala. Si todo va
/// bien Mixer se cierra y el instalador lo vuelve a abrir.
pub async fn install(app: AppHandle) -> Result<(), String> {
    let updates = app
        .try_state::<Updates>()
        .ok_or("El actualizador no está listo")?;
    if !updates.phase().begin(Phase::Asked) {
        return Err("Ya hay una actualización en curso".into());
    }
    let Some(mut update) = updates.take_pending() else {
        updates.finish();
        return Err("No hay ninguna actualización pendiente".into());
    };
    // El plugin no hereda el tiempo límite de la búsqueda para la descarga.
    update.timeout = Some(DOWNLOAD_TIMEOUT);

    emit(&app, json!({ "state": "downloading", "progress": 0 }));
    let (mut received, mut last_percent) = (0u64, None::<u64>);
    let progress_app = app.clone();
    let result = update
        .download_and_install(
            move |chunk, total| {
                received += chunk as u64;
                // Sin tamaño conocido, barra indeterminada (`null`).
                let percent = total
                    .filter(|t| *t > 0)
                    .map(|total| (received * 100 / total).min(100));
                if last_percent == Some(percent.unwrap_or(u64::MAX)) {
                    return;
                }
                last_percent = Some(percent.unwrap_or(u64::MAX));
                emit(
                    &progress_app,
                    json!({ "state": "downloading", "progress": percent }),
                );
            },
            || {},
        )
        .await;
    // En Windows, si salió bien, el proceso ya terminó: aquí solo llega un error.
    if let Err(e) = result {
        logs::warn(&format!("No se pudo instalar la actualización: {e}"));
        // El instalador no llegó a abrirse: Mixer sigue, con su ícono.
        if let Some(tray) = app.try_state::<Tray>() {
            tray.set_visible(true);
        }
        // Se conserva para poder reintentar desde el aviso.
        updates.set_pending(Some(update));
        updates.finish();
        emit(&app, json!({ "state": "error", "action": "install" }));
        return Err("No se pudo instalar la actualización".into());
    }
    updates.finish();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn una_busqueda_a_la_vez_y_la_pedida_se_ve() {
        let mut phase = Phase::default();
        assert!(phase.begin(Phase::Quiet));
        assert!(!phase.begin(Phase::Quiet), "ya se está buscando");
        // El usuario la pide mientras se busca en silencio: verá el resultado.
        assert_eq!(phase.ask(), Ask::Join);
        assert_eq!(phase, Phase::Asked);
        assert_eq!(phase.ask(), Ask::Busy);
        assert!(!phase.begin(Phase::Asked));
        phase = Phase::Idle;
        assert_eq!(phase.ask(), Ask::Start);
    }
}
