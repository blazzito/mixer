//! Nombres que comparten la DLL del efecto, el ayudante que la instala y
//! Mixer, que cambia los ajustes.

/// CLSID del efecto "Mixer Voz". No cambia nunca: Windows lo guarda en el
/// registro del micrófono.
pub const APO_CLSID: &str = "{52B6A394-98D5-4283-8D42-3D8747995951}";

/// CLSID del efecto "Mixer Sonido" (Mejorar sonido), en la misma DLL. No
/// cambia nunca: Windows lo guarda en el registro de cada salida.
pub const SOUND_CLSID: &str = "{ED5E30A7-C85C-4051-AC13-F7DC0666CC49}";
/// Clave de Mejorar sonido en HKLM (la crea el ayudante).
pub const SOUND_KEY: &str = r"SOFTWARE\Mixer\Sonido";
/// Ajustes de cada salida: `Salidas\{guid}` (como `Micros` en la voz).
pub const OUTPUTS_KEY: &str = r"SOFTWARE\Mixer\Sonido\Salidas";

/// Clave de los ajustes de una salida, en HKLM.
pub fn output_key(id: &str) -> Option<String> {
    Some(format!(r"{OUTPUTS_KEY}\{}", mic_guid(id)?))
}

/// Versión del efecto: se sube cuando cambia lo que hace la DLL, y entonces
/// Mixer ofrece actualizar la instalada (ver `tests/version_del_efecto.rs`).
/// La 1 es la de Mixer 0.7.0, la primera con Mejorar sonido. La 2 deja abrir
/// el micrófono con otros canales (WhatsApp pide mono a uno estéreo).
pub const EFFECT_VERSION: u32 = 2;

/// `APO_FLAG` de Mixer Voz: deben coincidir la frecuencia (4) y los bits (8),
/// pero no los canales, que los cambia el efecto.
pub const APO_FLAGS: u32 = 12;
/// `APO_FLAG` de Mixer Sonido: además, los canales (2).
pub const SOUND_FLAGS: u32 = 14;
/// DWORD en la clave CLSID de cada efecto: la versión instalada. Falta en lo
/// instalado antes de Mixer 0.9.
pub const VERSION_VALUE: &str = "Version";

/// IID de IAudioProcessingObject, que Windows exige en el registro del efecto.
pub const APO_INTERFACE: &str = "{FD7F2B29-24D0-4B5C-B177-592C39F9CA10}";

/// Clave del efecto en HKLM (la crea el ayudante).
pub const SETTINGS_KEY: &str = r"SOFTWARE\Mixer\Voz";

/// Ajustes de cada micrófono: `Micros\{guid}`. El ayudante deja que los
/// usuarios del equipo cambien sus valores, para que Mixer los ajuste sin
/// pedir administrador; el efecto solo los lee y los acota.
pub const MICS_KEY: &str = r"SOFTWARE\Mixer\Voz\Micros";

/// Valores (DWORD) de cada micrófono.
pub const ACTIVE_VALUE: &str = "Activo";
pub const HIGH_PASS_VALUE: &str = "Graves";
pub const CUTOFF_VALUE: &str = "CorteHz";
pub const NOISE_VALUE: &str = "Ruido";
pub const GATE_VALUE: &str = "Puerta";
/// Umbral de la puerta en dB bajo cero (50 = -50 dBFS).
pub const GATE_DB_VALUE: &str = "PuertaDb";
pub const GATE_OPEN_VALUE: &str = "PuertaAbreMs";
pub const GATE_CLOSE_VALUE: &str = "PuertaCierraMs";
pub const EQ_VALUE: &str = "Ecualizador";
pub const DEESS_VALUE: &str = "DeEsser";
pub const DEESS_AMOUNT_VALUE: &str = "DeEsserCantidad";
pub const LEVEL_VALUE: &str = "Nivelar";
pub const LEVEL_AMOUNT_VALUE: &str = "NivelarCantidad";
pub const GAIN_VALUE: &str = "Ganancia";
/// 0 = manual, 1 = automática.
pub const GAIN_AUTO_VALUE: &str = "GananciaAuto";
/// Ganancia manual en décimas de dB, con signo (DWORD como i32).
pub const GAIN_DB_VALUE: &str = "GananciaDb";
/// Nivel objetivo de la automática, en dB bajo cero.
pub const GAIN_TARGET_VALUE: &str = "GananciaObjetivo";
/// Mejorar sonido: "Subir volumen" (potenciador) y su porcentaje.
pub const BOOST_VALUE: &str = "Potenciar";
pub const BOOST_PCT_VALUE: &str = "PotenciarPct";
/// Mejorar sonido: "Protección de oídos" y su tope en dB bajo el máximo.
pub const PROTECT_VALUE: &str = "Proteccion";
pub const PROTECT_DB_VALUE: &str = "ProteccionDb";
/// Orden de la puerta, el ecualizador, el de-esser y el compresor: un
/// dígito por bloque (1234 = ese orden).
pub const ORDER_VALUE: &str = "Orden";

/// Campos de cada banda del ecualizador.
pub const BAND_ON: &str = "On";
pub const BAND_SHAPE: &str = "Tipo";
pub const BAND_HZ: &str = "Hz";
/// En décimas de dB, con signo (DWORD como i32).
pub const BAND_DB: &str = "Db";
/// En centésimas.
pub const BAND_Q: &str = "Q";

/// Nombre del valor de un campo de la banda `n` (1-8): `Eq3Hz`.
pub fn band_value(n: usize, field: &str) -> String {
    format!("Eq{n}{field}")
}
/// QWORD que escribe el efecto al prepararse en un micrófono: segundos
/// desde 1970. Así se sabe que Windows lo está usando en ese micrófono.
pub const LOADED_VALUE: &str = "Cargado";

/// Segundos desde 1970, para [`LOADED_VALUE`].
pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// El GUID de un micrófono, en minúsculas y con llaves, a partir de su
/// identificador de Windows (`{0.0.1.00000000}.{guid}`) o del GUID solo.
/// `None` si no tiene esa forma: nunca se usa texto libre en una ruta.
pub fn mic_guid(id: &str) -> Option<String> {
    let guid = id.rsplit('.').next()?;
    let inner = guid.strip_prefix('{')?.strip_suffix('}')?;
    let groups: Vec<&str> = inner.split('-').collect();
    let sizes = [8, 4, 4, 4, 12];
    let ok = groups.len() == sizes.len()
        && groups
            .iter()
            .zip(sizes)
            .all(|(g, n)| g.len() == n && g.bytes().all(|b| b.is_ascii_hexdigit()));
    ok.then(|| guid.to_ascii_lowercase())
}

/// QWORD que escribe Mixer mientras tiene el panel abierto (segundos desde
/// 1970): el efecto solo calcula y publica medidores si es reciente.
pub const WATCHING_VALUE: &str = "Mirando";
/// Cuánto dura un [`WATCHING_VALUE`]; Mixer lo renueva antes.
pub const WATCHING_SECS: u64 = 5;

/// Nombre de la memoria compartida con los medidores de un micrófono (la
/// crea el efecto, en el espacio global porque corre en otra sesión).
pub fn share_name(id: &str) -> Option<String> {
    Some(format!(r"Global\MixerVoz-{}", mic_guid(id)?))
}

/// Lo mismo para los medidores de una salida (Mejorar sonido).
pub fn sound_share_name(id: &str) -> Option<String> {
    Some(format!(r"Global\MixerSonido-{}", mic_guid(id)?))
}

/// Clave de los ajustes de un micrófono, en HKLM.
pub fn mic_key(id: &str) -> Option<String> {
    Some(format!(r"{MICS_KEY}\{}", mic_guid(id)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guid_del_microfono() {
        let want = Some("{b2157144-bcaf-4a0c-83fd-931251a5f68d}".to_string());
        assert_eq!(
            mic_guid("{0.0.1.00000000}.{B2157144-BCAF-4A0C-83FD-931251A5F68D}"),
            want
        );
        assert_eq!(mic_guid("{b2157144-bcaf-4a0c-83fd-931251a5f68d}"), want);
        assert_eq!(
            mic_key("{b2157144-bcaf-4a0c-83fd-931251a5f68d}").unwrap(),
            r"SOFTWARE\Mixer\Voz\Micros\{b2157144-bcaf-4a0c-83fd-931251a5f68d}"
        );
    }

    #[test]
    fn rechaza_lo_que_no_es_un_guid() {
        for bad in [
            "",
            "{}",
            r"{b2157144-bcaf-4a0c-83fd-931251a5f68d}\..",
            "{b2157144-bcaf-4a0c-83fd-931251a5f68}",
            "{g2157144-bcaf-4a0c-83fd-931251a5f68d}",
            "b2157144-bcaf-4a0c-83fd-931251a5f68d",
            "{0.0.1.00000000}.{b2157144-bcaf-4a0c-83fd}",
        ] {
            assert_eq!(mic_guid(bad), None, "{bad}");
        }
    }
}
