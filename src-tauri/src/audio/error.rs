//! Error propio de la capa de audio. Cada HRESULT de Windows se convierte en
//! [`AudioError::Windows`] con el nombre de la llamada que falló.

use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum AudioError {
    /// Una llamada a Windows devolvió un HRESULT de error.
    Windows {
        context: &'static str,
        code: i32,
        message: String,
    },
    /// No se pudo obtener `IAudioPolicyConfigFactory`: no se puede cambiar la
    /// salida por app (el resto sigue funcionando).
    PolicyUnavailable { code: i32, message: String },
    /// El id de dispositivo no tiene un formato válido.
    InvalidDeviceId(String),
    /// Volumen fuera de 0..=1 o no finito.
    InvalidVolume(f32),
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Windows {
                context,
                code,
                message,
            } => write!(f, "{context} falló (0x{:08X}): {message}", *code as u32),
            Self::PolicyUnavailable { code, message } => write!(
                f,
                "Windows no permite cambiar la salida por aplicación en este sistema (0x{:08X}): {message}",
                *code as u32
            ),
            Self::InvalidDeviceId(id) => write!(f, "id de dispositivo no válido: {id:?}"),
            Self::InvalidVolume(v) => write!(f, "volumen fuera de rango (0 a 1): {v}"),
        }
    }
}

impl std::error::Error for AudioError {}

impl AudioError {
    /// Windows negó el acceso (p. ej. la privacidad del micrófono).
    pub fn is_access_denied(&self) -> bool {
        // E_ACCESSDENIED
        matches!(self, Self::Windows { code, .. } if *code as u32 == 0x8007_0005)
    }
}

/// Añade contexto a un `windows::core::Result`.
pub(crate) trait Context<T> {
    fn ctx(self, context: &'static str) -> Result<T, AudioError>;
}

impl<T> Context<T> for windows::core::Result<T> {
    fn ctx(self, context: &'static str) -> Result<T, AudioError> {
        self.map_err(|e| AudioError::Windows {
            context,
            code: e.code().0,
            message: e.message(),
        })
    }
}
