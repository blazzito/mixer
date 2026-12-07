//! Callbacks que Windows llama cuando cambian dispositivos o sesiones.
//!
//! Regla: un callback solo manda un [`AudioEvent`] al motor y regresa. No
//! bloquea, no toca otros objetos COM y no puede entrar en pánico (lo único
//! que hace es llamar al `EventSink`, que envía por un canal `mpsc`).
//! Windows los llama desde sus propios hilos, por eso `EventSink` es `Send + Sync`.

#![allow(non_snake_case)]

use std::sync::Arc;

use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    AUDIO_VOLUME_NOTIFICATION_DATA, AudioSessionDisconnectReason, AudioSessionState, DEVICE_STATE,
    EDataFlow, ERole, IAudioSessionControl, IAudioSessionEvents, IAudioSessionEvents_Impl,
    IAudioSessionNotification, IAudioSessionNotification_Impl, IMMNotificationClient,
    IMMNotificationClient_Impl, eCapture, eRender,
};
use windows::core::{BOOL, GUID, PCWSTR, Ref, Result, implement};

use super::device_policy::LISTEN_FMTID;
use super::sessions::MIXER_EVENT_CONTEXT;
use super::volume_keys::VolumeKey;

/// Qué cambió. El motor decide qué volver a consultar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioEvent {
    /// Se conectó, desconectó o habilitó un dispositivo, o cambió el predeterminado.
    DevicesChanged,
    /// Apareció una sesión, o una cambió de estado o se desconectó.
    SessionsChanged,
    /// Alguien que no es Mixer cambió el volumen o el silencio de una sesión.
    ExternalVolumeChange,
    /// Cambió el micrófono predeterminado de Windows.
    InputsChanged,
    /// Alguien que no es Mixer cambió el volumen o silencio de la salida
    /// predeterminada (el Maestro): el dial, las teclas de volumen, Windows…
    OutputVolumeChanged,
    /// Alguien que no es Mixer cambió el volumen, el silencio o "Escuchar
    /// este dispositivo" del micrófono.
    MicChanged,
    /// Se presionó una tecla de volumen con un canal marcado para el dial.
    VolumeKey(VolumeKey),
    /// Se pulsó o se soltó el atajo del micrófono.
    MicHotkey(super::mic_hotkey::HotkeyEdge),
}

/// Destino de los avisos. Debe ser rápido y no entrar en pánico.
pub type EventSink = Arc<dyn Fn(AudioEvent) + Send + Sync>;

// --- Dispositivos -----------------------------------------------------------

#[implement(IMMNotificationClient)]
pub(crate) struct DeviceCallback {
    sink: EventSink,
}

impl DeviceCallback {
    pub(crate) fn new(sink: EventSink) -> Self {
        Self { sink }
    }
}

impl IMMNotificationClient_Impl for DeviceCallback_Impl {
    fn OnDeviceStateChanged(&self, _id: &PCWSTR, _state: DEVICE_STATE) -> Result<()> {
        (self.sink)(AudioEvent::DevicesChanged);
        Ok(())
    }

    fn OnDeviceAdded(&self, _id: &PCWSTR) -> Result<()> {
        (self.sink)(AudioEvent::DevicesChanged);
        Ok(())
    }

    fn OnDeviceRemoved(&self, _id: &PCWSTR) -> Result<()> {
        (self.sink)(AudioEvent::DevicesChanged);
        Ok(())
    }

    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, _role: ERole, _id: &PCWSTR) -> Result<()> {
        if flow == eRender {
            (self.sink)(AudioEvent::DevicesChanged);
        } else if flow == eCapture {
            (self.sink)(AudioEvent::InputsChanged);
        }
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _id: &PCWSTR, key: &PROPERTYKEY) -> Result<()> {
        // Llega muy a menudo (formato, volumen…); solo interesa "Escuchar".
        if key.fmtid == LISTEN_FMTID {
            (self.sink)(AudioEvent::MicChanged);
        }
        Ok(())
    }
}

// --- Sesiones nuevas en un dispositivo ----------------------------------------

#[implement(IAudioSessionNotification)]
pub(crate) struct SessionCreatedCallback {
    sink: EventSink,
}

impl SessionCreatedCallback {
    pub(crate) fn new(sink: EventSink) -> Self {
        Self { sink }
    }
}

impl IAudioSessionNotification_Impl for SessionCreatedCallback_Impl {
    fn OnSessionCreated(&self, _session: Ref<IAudioSessionControl>) -> Result<()> {
        (self.sink)(AudioEvent::SessionsChanged);
        Ok(())
    }
}

// --- Cambios en una sesión ----------------------------------------------------

#[implement(IAudioSessionEvents)]
pub(crate) struct SessionEventsCallback {
    sink: EventSink,
}

impl SessionEventsCallback {
    pub(crate) fn new(sink: EventSink) -> Self {
        Self { sink }
    }
}

impl IAudioSessionEvents_Impl for SessionEventsCallback_Impl {
    fn OnDisplayNameChanged(&self, _name: &PCWSTR, _context: *const GUID) -> Result<()> {
        Ok(())
    }

    fn OnIconPathChanged(&self, _path: &PCWSTR, _context: *const GUID) -> Result<()> {
        Ok(())
    }

    fn OnSimpleVolumeChanged(&self, _volume: f32, _mute: BOOL, context: *const GUID) -> Result<()> {
        // SAFETY: Windows pasa un puntero nulo o uno a un GUID válido durante
        // toda la llamada; `as_ref` maneja el nulo y solo se lee.
        let ours = unsafe { context.as_ref() }.is_some_and(|g| *g == MIXER_EVENT_CONTEXT);
        if !ours {
            (self.sink)(AudioEvent::ExternalVolumeChange);
        }
        Ok(())
    }

    fn OnChannelVolumeChanged(
        &self,
        _count: u32,
        _volumes: *const f32,
        _changed: u32,
        _context: *const GUID,
    ) -> Result<()> {
        Ok(())
    }

    fn OnGroupingParamChanged(&self, _param: *const GUID, _context: *const GUID) -> Result<()> {
        Ok(())
    }

    fn OnStateChanged(&self, _state: AudioSessionState) -> Result<()> {
        (self.sink)(AudioEvent::SessionsChanged);
        Ok(())
    }

    fn OnSessionDisconnected(&self, _reason: AudioSessionDisconnectReason) -> Result<()> {
        (self.sink)(AudioEvent::SessionsChanged);
        Ok(())
    }
}

// --- Volumen de un dispositivo ------------------------------------------------

#[implement(IAudioEndpointVolumeCallback)]
pub(crate) struct EndpointVolumeCallback {
    sink: EventSink,
    /// Qué aviso manda (depende de qué dispositivo se vigila).
    event: AudioEvent,
}

impl EndpointVolumeCallback {
    pub(crate) fn new(sink: EventSink, event: AudioEvent) -> Self {
        Self { sink, event }
    }
}

impl IAudioEndpointVolumeCallback_Impl for EndpointVolumeCallback_Impl {
    fn OnNotify(&self, data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        // SAFETY: Windows pasa un puntero nulo o uno válido durante toda la
        // llamada; `as_ref` maneja el nulo y solo se lee el GUID de contexto.
        let ours =
            unsafe { data.as_ref() }.is_some_and(|d| d.guidEventContext == MIXER_EVENT_CONTEXT);
        if !ours {
            (self.sink)(self.event);
        }
        Ok(())
    }
}
