//! Lo que el ayudante necesita de Windows fuera del registro: reiniciar el
//! servicio de audio (con los servicios que dependen de él) y abrir un
//! momento el micrófono para comprobar que Windows cargó el efecto.
//!
//! Todo el `unsafe` del ayudante está aquí, con su `// SAFETY:`.

#![allow(unsafe_code)]

use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};
use windows::Win32::System::Services::{
    CloseServiceHandle, ControlService, ENUM_SERVICE_STATUSW, EnumDependentServicesW,
    OpenSCManagerW, OpenServiceW, QueryServiceStatus, SC_HANDLE, SC_MANAGER_CONNECT,
    SERVICE_ACTIVE, SERVICE_CONTROL_STOP, SERVICE_ENUMERATE_DEPENDENTS, SERVICE_QUERY_STATUS,
    SERVICE_RUNNING, SERVICE_START, SERVICE_STATUS, SERVICE_STATUS_CURRENT_STATE, SERVICE_STOP,
    SERVICE_STOPPED, StartServiceW,
};
use windows::core::{HSTRING, PCWSTR};

/// Las DLL que se carguen después de arrancar (las que piden otras DLL del
/// sistema) se buscan solo en System32, nunca en la carpeta del ayudante.
/// Las que importa al arrancar ya van así por `/DEPENDENTLOADFLAG` (build.rs).
pub fn harden_dll_search() {
    use windows::Win32::System::LibraryLoader::{
        LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
    };
    // SAFETY: solo cambia el orden de búsqueda de DLL de este proceso.
    let _ = unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
}

/// El "Generador de extremos de audio": lee la configuración de efectos de
/// cada dispositivo. Reiniciarlo arrastra al audio de Windows (Audiosrv) y a
/// lo que dependa de él.
const AUDIO_SERVICE: &str = "AudioEndpointBuilder";
const SERVICE_TIMEOUT: Duration = Duration::from_secs(30);

/// Un handle del administrador de servicios que se cierra solo.
struct Handle(SC_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: handle abierto por nosotros y cerrado una sola vez.
        let _ = unsafe { CloseServiceHandle(self.0) };
    }
}

fn open_service(scm: &Handle, name: &str, access: u32) -> Result<Handle, String> {
    // SAFETY: `scm` es válido y el nombre vive durante la llamada.
    unsafe { OpenServiceW(scm.0, &HSTRING::from(name), access) }
        .map(Handle)
        .map_err(|e| format!("no se pudo abrir el servicio {name}: {e}"))
}

fn state(service: &Handle) -> Option<SERVICE_STATUS_CURRENT_STATE> {
    let mut status = SERVICE_STATUS::default();
    // SAFETY: `service` es válido y `status` es un destino válido.
    unsafe { QueryServiceStatus(service.0, &mut status) }.ok()?;
    Some(status.dwCurrentState)
}

fn wait_for(service: &Handle, want: SERVICE_STATUS_CURRENT_STATE) -> bool {
    let start = Instant::now();
    while start.elapsed() < SERVICE_TIMEOUT {
        if state(service) == Some(want) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    false
}

fn stop(service: &Handle) {
    let mut status = SERVICE_STATUS::default();
    // SAFETY: `service` es válido y `status` es un destino válido.
    let _ = unsafe { ControlService(service.0, SERVICE_CONTROL_STOP, &mut status) };
    wait_for(service, SERVICE_STOPPED);
}

fn start(service: &Handle) -> bool {
    // SAFETY: `service` es válido; sin argumentos.
    let _ = unsafe { StartServiceW(service.0, None) };
    wait_for(service, SERVICE_RUNNING)
}

/// Servicios en marcha que dependen del audio (en el orden en que hay que
/// detenerlos; se arrancan al revés).
fn running_dependents(audio: &Handle) -> Vec<String> {
    let (mut needed, mut count) = (0u32, 0u32);
    // SAFETY: primera llamada solo para saber el tamaño necesario.
    let _ = unsafe {
        EnumDependentServicesW(audio.0, SERVICE_ACTIVE, None, 0, &mut needed, &mut count)
    };
    if needed == 0 {
        return Vec::new();
    }
    let slots = (needed as usize).div_ceil(size_of::<ENUM_SERVICE_STATUSW>());
    let mut buffer = vec![ENUM_SERVICE_STATUSW::default(); slots];
    let bytes = (buffer.len() * size_of::<ENUM_SERVICE_STATUSW>()) as u32;
    // SAFETY: el búfer tiene `bytes` bytes alineados para la estructura;
    // Windows escribe `count` entradas y sus textos dentro del mismo búfer.
    let listed = unsafe {
        EnumDependentServicesW(
            audio.0,
            SERVICE_ACTIVE,
            Some(buffer.as_mut_ptr()),
            bytes,
            &mut needed,
            &mut count,
        )
    };
    if listed.is_err() {
        return Vec::new();
    }
    buffer
        .iter()
        .take(count as usize)
        // SAFETY: Windows dejó cada nombre como texto terminado en cero
        // dentro del búfer, que sigue vivo.
        .filter_map(|entry| unsafe { entry.lpServiceName.to_string() }.ok())
        .collect()
}

/// Reinicia el audio de Windows (desde el generador de extremos, para que
/// relea la configuración de efectos) y vuelve a arrancar los servicios que
/// dependían de él y estaban en marcha (Audiosrv, Realtek, ASUS…).
pub fn restart_audio() -> Result<(), String> {
    // SAFETY: equipo local, base de datos por defecto.
    let scm = unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) }
        .map(Handle)
        .map_err(|e| format!("hace falta una terminal de administrador ({e})"))?;
    let access = SERVICE_STOP | SERVICE_START | SERVICE_QUERY_STATUS | SERVICE_ENUMERATE_DEPENDENTS;
    let audio = open_service(&scm, AUDIO_SERVICE, access)?;
    let dependents = running_dependents(&audio);

    println!("Reiniciando el audio de Windows…");
    let opened: Vec<(String, Handle)> = dependents
        .iter()
        .filter_map(|name| {
            let access = SERVICE_STOP | SERVICE_START | SERVICE_QUERY_STATUS;
            open_service(&scm, name, access)
                .ok()
                .map(|h| (name.clone(), h))
        })
        .collect();
    for (_, service) in &opened {
        stop(service);
    }
    stop(&audio);
    if !start(&audio) {
        return Err("el audio de Windows no volvió a arrancar; reinicia el equipo".into());
    }
    for (name, service) in opened.iter().rev() {
        if !start(service) {
            println!("  Aviso: no volvió a arrancar el servicio {name}.");
        }
    }
    Ok(())
}

/// Abre el dispositivo (un micrófono sin leer el audio, o una salida sin
/// mandarle nada: suena silencio) mientras `check` no diga que ya está,
/// hasta `timeout`. Devuelve lo último que dijo `check`.
pub fn with_endpoint_open(
    endpoint_id: &str,
    timeout: Duration,
    mut check: impl FnMut() -> bool,
) -> Result<bool, String> {
    // SAFETY: COM en este hilo; se cierra al final con CoUninitialize.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .ok()
        .map_err(|e| format!("no se pudo iniciar COM: {e}"))?;
    let result = (|| {
        // SAFETY: objetos COM usados solo en este hilo.
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .map_err(|e| format!("no se pudo abrir el audio: {e}"))?;
            let device = enumerator
                .GetDevice(&HSTRING::from(endpoint_id))
                .map_err(|e| format!("no se encontró el dispositivo: {e}"))?;
            let client: IAudioClient = device
                .Activate(CLSCTX_ALL, None)
                .map_err(|e| format!("no se pudo abrir el dispositivo: {e}"))?;
            let format = client
                .GetMixFormat()
                .map_err(|e| format!("no se pudo leer el formato: {e}"))?;
            // 100 ms de búfer, modo compartido: pasa por el motor de audio.
            let initialized =
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 1_000_000, 0, format, None);
            CoTaskMemFree(Some(format as *const _));
            initialized.map_err(|e| format!("no se pudo abrir el dispositivo: {e}"))?;
            client
                .Start()
                .map_err(|e| format!("no se pudo abrir el dispositivo: {e}"))?;
            let start = Instant::now();
            let mut ok = check();
            while !ok && start.elapsed() < timeout {
                std::thread::sleep(Duration::from_millis(500));
                ok = check();
            }
            let _ = client.Stop();
            Ok(ok)
        }
    })();
    // SAFETY: pareja del CoInitializeEx de arriba; los objetos COM ya se soltaron.
    unsafe { CoUninitialize() };
    result
}

/// Deja que los usuarios del equipo (Usuarios integrados) y el motor de
/// audio (Servicio local) lean y cambien los valores de la clave
/// `HKLM\<path>` y de sus subclaves, sin crear ni borrar claves: así Mixer
/// ajusta el efecto sin pedir administrador, y el efecto anota cuándo se
/// cargó. Se suma a los permisos heredados, que siguen igual.
pub fn let_users_set_values(path: &str) -> Result<(), String> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1, SE_REGISTRY_KEY,
        SetNamedSecurityInfoW,
    };
    use windows::Win32::Security::{
        ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, PSECURITY_DESCRIPTOR,
        UNPROTECTED_DACL_SECURITY_INFORMATION,
    };
    use windows::core::BOOL;

    // 0x2001B = leer valores, cambiar valores, listar subclaves, avisos y
    // leer permisos. OICI: también para las subclaves (cada micrófono).
    const SDDL: &str = "D:(A;OICI;0x2001b;;;BU)(A;OICI;0x2001b;;;LS)";
    let fail =
        |e: &dyn std::fmt::Display| format!("no se pudieron dar permisos a los ajustes: {e}");

    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: SDDL constante; Windows reserva `sd`, que se libera abajo.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            &HSTRING::from(SDDL),
            SDDL_REVISION_1,
            &mut sd,
            None,
        )
    }
    .map_err(|e| fail(&e))?;
    let result = (|| {
        let mut present = BOOL(0);
        let mut defaulted = BOOL(0);
        let mut dacl: *mut ACL = std::ptr::null_mut();
        // SAFETY: `sd` es el descriptor válido de arriba; las salidas son
        // variables locales. `dacl` apunta dentro de `sd`, que sigue vivo.
        unsafe { GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted) }
            .map_err(|e| fail(&e))?;
        if !present.as_bool() || dacl.is_null() {
            return Err(fail(&"descriptor sin lista de acceso"));
        }
        let object = HSTRING::from(format!(r"MACHINE\{path}"));
        // SAFETY: nombre y lista de acceso válidos durante la llamada.
        let code = unsafe {
            SetNamedSecurityInfoW(
                &object,
                SE_REGISTRY_KEY,
                DACL_SECURITY_INFORMATION | UNPROTECTED_DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(dacl),
                None,
            )
        };
        code.ok().map_err(|e| fail(&e))
    })();
    // SAFETY: memoria que reservó ConvertStringSecurityDescriptor…, una vez.
    unsafe { LocalFree(Some(HLOCAL(sd.0))) };
    result
}
