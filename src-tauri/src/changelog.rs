//! Novedades de cada versión: `CHANGELOG.md` (raíz del repositorio) va
//! dentro de la app al compilar. Al abrir una versión nueva se muestra su
//! sección, sin usar la red. `scripts/release.ps1` publica la misma sección
//! como notas del release en GitHub.
//!
//! Formato: una sección por versión, que empieza con `## <versión>`.

const CHANGELOG: &str = include_str!("../../CHANGELOG.md");

/// Texto de la sección de `version` (sin el título), o `None` si no hay.
pub fn notes_for(version: &str) -> Option<&'static str> {
    section(CHANGELOG, version)
}

fn section<'a>(text: &'a str, version: &str) -> Option<&'a str> {
    let mut start = None;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let heading = line.trim_end().strip_prefix("## ").map(str::trim);
        match (start, heading) {
            (None, Some(v)) if v == version => start = Some(offset + line.len()),
            (Some(begin), Some(_)) => return Some(text[begin..offset].trim()),
            _ => {}
        }
        offset += line.len();
    }
    start.map(|begin| text[begin..].trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# Novedades\r\n\r\n## 0.2.0\r\n\r\n- Micrófono\r\n- Tema claro\r\n\r\n## 0.1.1\n\n- Prueba\n";

    #[test]
    fn toma_solo_la_seccion_de_la_version() {
        assert_eq!(
            section(SAMPLE, "0.2.0"),
            Some("- Micrófono\r\n- Tema claro")
        );
        assert_eq!(section(SAMPLE, "0.1.1"), Some("- Prueba"));
        assert_eq!(section(SAMPLE, "0.1.0"), None);
        assert_eq!(section(SAMPLE, "0.2"), None);
    }

    #[test]
    fn la_version_actual_tiene_notas() {
        let notes = notes_for(crate::state::CURRENT_VERSION);
        assert!(
            notes.is_some_and(|n| !n.is_empty()),
            "falta la sección de esta versión en CHANGELOG.md"
        );
    }
}
