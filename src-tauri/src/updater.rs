//! "Buscar actualizaciones…" (bandeja). Es lo único de Mixer que usa la red,
//! y solo cuando el usuario lo pide: no hay comprobaciones automáticas.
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

/// Actualización encontrada, a la espera de que el usuario la acepte.
#[derive(Default)]
pub struct Updates {
    pending: Mutex<Option<Update>>,
    busy: AtomicBool,
}

impl Updates {
    fn set_pending(&self, update: Option<Update>) {
        if let Ok(mut pending) = self.pending.lock() {
            *pending = update;
        }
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
    if updates.busy.swap(true, Ordering::AcqRel) {
        return; // ya hay una búsqueda o descarga en curso
    }
    // Lo encontrado en una búsqueda anterior ya no vale.
    updates.set_pending(None);
    emit(app, json!({ "state": "checking" }));
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let result = match updater(&app) {
            Ok(updater) => updater.check().await,
            Err(e) => Err(e),
        };
        let current = app.package_info().version.to_string();
        let updates = app.state::<Updates>();
        match result {
            Ok(Some(update)) => {
                let payload = json!({
                    "state": "available",
                    "version": update.version,
                    "current": current,
                    "notes": update.body,
                });
                // Se guarda antes de avisar: "Actualizar" ya la encuentra.
                updates.set_pending(Some(update));
                emit(&app, payload);
            }
            Ok(None) => emit(&app, json!({ "state": "upToDate", "current": current })),
            Err(e) => {
                logs::warn(&format!("No se pudo buscar actualizaciones: {e}"));
                emit(&app, json!({ "state": "error", "action": "check" }));
            }
        }
        updates.busy.store(false, Ordering::Release);
    });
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
    if updates.busy.swap(true, Ordering::AcqRel) {
        return Err("Ya hay una actualización en curso".into());
    }
    let Some(mut update) = updates.take_pending() else {
        updates.busy.store(false, Ordering::Release);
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
        updates.busy.store(false, Ordering::Release);
        emit(&app, json!({ "state": "error", "action": "install" }));
        return Err("No se pudo instalar la actualización".into());
    }
    updates.busy.store(false, Ordering::Release);
    Ok(())
}
