//! Prueba de concepto del audio (fase 1), sin interfaz.
//!
//! Uso (desde src-tauri/):
//!   cargo run --example audio_poc -- devices
//!   cargo run --example audio_poc -- sessions
//!   cargo run --example audio_poc -- volume <exe> <0-100>
//!   cargo run --example audio_poc -- route <exe> <deviceId|default>
//!   cargo run --example audio_poc -- where <exe>
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::process::ExitCode;

use mixer_lib::audio::devices::DeviceEnumerator;
use mixer_lib::audio::policy::AudioPolicy;
use mixer_lib::audio::{ComThread, sessions};

const USAGE: &str = "uso: audio_poc devices | sessions | volume <exe> <0-100> | route <exe> <deviceId|default> | where <exe>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let com = ComThread::init().map_err(|e| e.to_string())?;
    let devices = DeviceEnumerator::new(&com).map_err(|e| e.to_string())?;
    let args: Vec<&str> = args.iter().map(String::as_str).collect();

    match args.as_slice() {
        ["devices"] => list_devices(&devices),
        ["sessions"] => list_sessions(&devices),
        ["volume", exe, percent] => set_volume(&devices, exe, percent),
        ["route", exe, target] => route(&com, &devices, exe, target),
        ["where", exe] => show_route(&com, &devices, exe),
        _ => Err(USAGE.to_owned()),
    }
}

fn list_devices(devices: &DeviceEnumerator) -> Result<(), String> {
    let default = devices.default_output_id().map_err(|e| e.to_string())?;
    for d in devices.outputs().map_err(|e| e.to_string())? {
        let mark = if Some(&d.id) == default.as_ref() {
            "*"
        } else {
            " "
        };
        println!("{mark} {}  {}  [{:?}]", d.id, d.name, d.kind);
    }
    println!("(* = predeterminado de Windows)");
    Ok(())
}

fn list_sessions(devices: &DeviceEnumerator) -> Result<(), String> {
    let names: std::collections::HashMap<String, String> = devices
        .outputs()
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|d| (d.id, d.name))
        .collect();

    println!(
        "{:>7}  {:<26} {:>5} {:>5} {:>6}  {:<7} dispositivo",
        "PID", "exe", "vol", "mute", "pico", "estado"
    );
    for s in sessions::enumerate(devices).map_err(|e| e.to_string())? {
        match s.info() {
            Ok(i) => println!(
                "{:>7}  {:<26} {:>4.0}% {:>5} {:>6.3}  {:<7} {}",
                i.pid,
                i.exe.as_deref().unwrap_or("?"),
                i.volume * 100.0,
                if i.muted { "sí" } else { "no" },
                i.peak,
                if i.active { "suena" } else { "quieta" },
                names
                    .get(&i.device_id)
                    .map_or(i.device_id.as_str(), String::as_str),
            ),
            Err(e) => println!("{:>7}  (error: {e})", s.pid),
        }
    }
    Ok(())
}

fn set_volume(devices: &DeviceEnumerator, exe: &str, percent: &str) -> Result<(), String> {
    let percent: f32 = percent
        .parse()
        .map_err(|_| format!("porcentaje no válido: {percent}"))?;
    if !(0.0..=100.0).contains(&percent) {
        return Err("el volumen va de 0 a 100".into());
    }
    let exe = exe.to_lowercase();
    let mut changed = 0;
    for s in sessions::enumerate(devices).map_err(|e| e.to_string())? {
        if s.exe.as_deref() == Some(exe.as_str()) {
            s.set_volume(percent / 100.0).map_err(|e| e.to_string())?;
            changed += 1;
        }
    }
    if changed == 0 {
        return Err(format!(
            "no hay sesiones de {exe} (¿está sonando o abierta?)"
        ));
    }
    println!("{exe}: volumen {percent}% en {changed} sesión(es)");
    Ok(())
}

fn pids_of(devices: &DeviceEnumerator, exe: &str) -> Result<BTreeSet<u32>, String> {
    let exe = exe.to_lowercase();
    let pids: BTreeSet<u32> = sessions::enumerate(devices)
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|s| s.exe.as_deref() == Some(exe.as_str()))
        .map(|s| s.pid)
        .collect();
    if pids.is_empty() {
        return Err(format!(
            "no hay sesiones de {exe} (¿está sonando o abierta?)"
        ));
    }
    Ok(pids)
}

fn route(
    com: &ComThread,
    devices: &DeviceEnumerator,
    exe: &str,
    target: &str,
) -> Result<(), String> {
    let target = if target.eq_ignore_ascii_case("default") {
        None
    } else {
        // Solo se aceptan dispositivos que existen ahora mismo.
        let known = devices.outputs().map_err(|e| e.to_string())?;
        if !known.iter().any(|d| d.id == target) {
            return Err(format!("{target} no es una salida activa (mira `devices`)"));
        }
        Some(target)
    };
    let policy = AudioPolicy::new(com).map_err(|e| e.to_string())?;
    for pid in pids_of(devices, exe)? {
        policy
            .set_app_output(pid, target)
            .map_err(|e| e.to_string())?;
        println!(
            "PID {pid}: salida -> {}",
            target.unwrap_or("predeterminado de Windows")
        );
    }
    Ok(())
}

fn show_route(com: &ComThread, devices: &DeviceEnumerator, exe: &str) -> Result<(), String> {
    let policy = AudioPolicy::new(com).map_err(|e| e.to_string())?;
    for pid in pids_of(devices, exe)? {
        let out = policy.app_output(pid).map_err(|e| e.to_string())?;
        println!(
            "PID {pid}: {}",
            out.as_deref().unwrap_or("predeterminado de Windows")
        );
    }
    Ok(())
}
