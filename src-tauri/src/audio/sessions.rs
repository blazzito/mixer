//! Sesiones de audio por aplicación (IAudioSessionManager2) con su volumen
//! (ISimpleAudioVolume) y su nivel (IAudioMeterInformation).

use std::marker::PhantomData;

use windows::Win32::Foundation::S_OK;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, AudioSessionStateExpired, IAudioSessionControl2,
    IAudioSessionManager2, IMMDevice, ISimpleAudioVolume,
};
use windows::Win32::System::Com::CLSCTX_ALL;
use windows::core::{GUID, Interface};

use super::com::ComThread;
use super::devices::DeviceEnumerator;
use super::error::Context;
use super::process::exe_name;
use super::{AudioError, AudioResult};

/// Contexto que Mixer pasa al cambiar volúmenes. Windows lo devuelve en las
/// notificaciones, así el motor (fase 2) distingue sus propios cambios de los
/// que hace el usuario desde el mezclador de Windows.
pub const MIXER_EVENT_CONTEXT: GUID = GUID::from_u128(0x6d1f3c2a_8b4e_4f7a_9c11_5e2d7a90b3c4);

/// Foto de una sesión en un momento dado.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionInfo {
    pub pid: u32,
    /// Ejecutable en minúsculas; `None` si Windows no deja consultarlo.
    pub exe: Option<String>,
    /// Dispositivo por el que suena la sesión ahora.
    pub device_id: String,
    pub volume: f32,
    pub muted: bool,
    /// Nivel pico actual, 0 a 1.
    pub peak: f32,
    /// `true` si está reproduciendo ahora mismo.
    pub active: bool,
}

/// Una sesión de una app en un dispositivo. No es `Send` y no puede vivir más
/// que su `ComThread` (tiempo de vida `'com`).
pub struct AudioSession<'com> {
    pub pid: u32,
    pub exe: Option<String>,
    pub device_id: String,
    control: IAudioSessionControl2,
    volume: ISimpleAudioVolume,
    meter: IAudioMeterInformation,
    _com: PhantomData<&'com ComThread>,
}

impl AudioSession<'_> {
    pub fn info(&self) -> AudioResult<SessionInfo> {
        // SAFETY: las interfaces se obtuvieron de la misma sesión válida y
        // siguen vivas mientras exista `self` (vale también para las siguientes).
        let volume = unsafe { self.volume.GetMasterVolume() }.ctx("GetMasterVolume")?;
        // SAFETY: ver arriba.
        let muted = unsafe { self.volume.GetMute() }.ctx("GetMute")?.as_bool();
        // SAFETY: ver arriba.
        let state = unsafe { self.control.GetState() }.ctx("IAudioSessionControl::GetState")?;
        Ok(SessionInfo {
            pid: self.pid,
            exe: self.exe.clone(),
            device_id: self.device_id.clone(),
            volume,
            muted,
            peak: self.peak()?,
            active: state == AudioSessionStateActive,
        })
    }

    /// Nivel pico actual (0 a 1).
    pub fn peak(&self) -> AudioResult<f32> {
        // SAFETY: `meter` es una interfaz válida de esta sesión.
        unsafe { self.meter.GetPeakValue() }.ctx("GetPeakValue")
    }

    /// Fija el volumen de la sesión (0 a 1). Rechaza valores fuera de rango.
    pub fn set_volume(&self, volume: f32) -> AudioResult<()> {
        if !(0.0..=1.0).contains(&volume) {
            return Err(AudioError::InvalidVolume(volume));
        }
        // SAFETY: `self.volume` es una interfaz viva de esta sesión y el
        // puntero al GUID apunta a una constante promovida a 'static, válida
        // durante toda la llamada. (El rango 0..=1 se comprueba arriba solo
        // para dar un error claro; fuera de rango Windows daría E_INVALIDARG.)
        unsafe { self.volume.SetMasterVolume(volume, &MIXER_EVENT_CONTEXT) }.ctx("SetMasterVolume")
    }

    pub fn set_muted(&self, muted: bool) -> AudioResult<()> {
        // SAFETY: igual que en `set_volume`: interfaz viva y GUID 'static.
        unsafe { self.volume.SetMute(muted, &MIXER_EVENT_CONTEXT) }.ctx("SetMute")
    }
}

/// Todas las sesiones de apps en todas las salidas activas.
///
/// Omite la sesión de "Sonidos del sistema", las de PID 0 y las ya caducadas.
/// Si un dispositivo o una sesión fallan (p. ej. se desconectó a mitad de la
/// consulta) se saltan y se sigue con los demás.
pub fn enumerate<'com>(devices: &DeviceEnumerator<'com>) -> AudioResult<Vec<AudioSession<'com>>> {
    let mut sessions = Vec::new();
    for (device_id, device) in devices.active_outputs()? {
        if let Ok(list) = sessions_on_device(&device_id, &device) {
            sessions.extend(list);
        }
    }
    Ok(sessions)
}

fn sessions_on_device<'com>(
    device_id: &str,
    device: &IMMDevice,
) -> AudioResult<Vec<AudioSession<'com>>> {
    // SAFETY: `device` es un IMMDevice válido; sin parámetros de activación.
    let manager: IAudioSessionManager2 =
        unsafe { device.Activate(CLSCTX_ALL, None) }.ctx("Activate(IAudioSessionManager2)")?;
    // SAFETY: `manager` es válido.
    let list = unsafe { manager.GetSessionEnumerator() }.ctx("GetSessionEnumerator")?;
    // SAFETY: `list` es válido.
    let count = unsafe { list.GetCount() }.ctx("IAudioSessionEnumerator::GetCount")?;

    let mut out = Vec::new();
    for i in 0..count {
        if let Ok(Some(session)) = open_session(&list, i, device_id) {
            out.push(session);
        }
    }
    Ok(out)
}

fn open_session<'com>(
    list: &windows::Win32::Media::Audio::IAudioSessionEnumerator,
    index: i32,
    device_id: &str,
) -> AudioResult<Option<AudioSession<'com>>> {
    // SAFETY: `list` es un IAudioSessionEnumerator vivo. (Un índice fuera de
    // rango solo daría un error, no comportamiento indefinido.)
    let control = unsafe { list.GetSession(index) }.ctx("GetSession")?;
    let control: IAudioSessionControl2 = control.cast().ctx("QI IAudioSessionControl2")?;

    // SAFETY: `control` es válido. Devuelve S_OK solo para "Sonidos del sistema".
    if unsafe { control.IsSystemSoundsSession() } == S_OK {
        return Ok(None);
    }
    // SAFETY: `control` es válido.
    if unsafe { control.GetState() }.ctx("GetState")? == AudioSessionStateExpired {
        return Ok(None);
    }
    // SAFETY: `control` es válido.
    let pid = unsafe { control.GetProcessId() }.ctx("GetProcessId")?;
    if pid == 0 {
        return Ok(None);
    }

    Ok(Some(AudioSession {
        pid,
        exe: exe_name(pid),
        device_id: device_id.to_owned(),
        volume: control.cast().ctx("QI ISimpleAudioVolume")?,
        meter: control.cast().ctx("QI IAudioMeterInformation")?,
        control,
        _com: PhantomData,
    }))
}
