//! Nombres que comparten la DLL del efecto y el ayudante que la instala.

/// CLSID del efecto "Mixer Voz". No cambia nunca: Windows lo guarda en el
/// registro del micrófono.
pub const APO_CLSID: &str = "{52B6A394-98D5-4283-8D42-3D8747995951}";

/// IID de IAudioProcessingObject, que Windows exige en el registro del efecto.
pub const APO_INTERFACE: &str = "{FD7F2B29-24D0-4B5C-B177-592C39F9CA10}";

/// Ajustes del efecto (HKLM, los escribe el ayudante; el efecto solo lee).
pub const SETTINGS_KEY: &str = r"SOFTWARE\Mixer\Voz";

/// Frecuencia de corte del filtro de graves, en Hz (DWORD).
pub const CUTOFF_VALUE: &str = "CorteHz";

pub const DEFAULT_CUTOFF_HZ: u32 = 80;
const MIN_CUTOFF_HZ: u32 = 20;
/// Alto a propósito para la prueba "voz de teléfono", que se nota al oído.
const MAX_CUTOFF_HZ: u32 = 4_000;

/// Lo que venga del registro se acota: el efecto nunca confía en él.
pub fn clamp_cutoff(hz: u32) -> u32 {
    hz.clamp(MIN_CUTOFF_HZ, MAX_CUTOFF_HZ)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_corte_se_acota() {
        assert_eq!(clamp_cutoff(0), 20);
        assert_eq!(clamp_cutoff(80), 80);
        assert_eq!(clamp_cutoff(u32::MAX), 4_000);
    }
}
