//! Novedades de cada versión: `CHANGELOG.md` (español) y `CHANGELOG.en.md`
//! (inglés, desde la 0.7.0), en la raíz del repositorio, van dentro de la
//! app al compilar. Al abrir una versión nueva se muestra su sección en el
//! idioma en uso, sin usar la red. `scripts/release.ps1` publica las dos
//! como notas del release en GitHub.
//!
//! Formato: una sección por versión, que empieza con `## <versión>`.

const CHANGELOG: &str = include_str!("../../CHANGELOG.md");
const CHANGELOG_EN: &str = include_str!("../../CHANGELOG.en.md");

/// Texto de la sección de `version` (sin el título) en el idioma en uso, o
/// `None` si no hay. En inglés, si esa versión no tiene notas en inglés
/// (las anteriores a la 0.7.0), las de español.
pub fn notes_for(version: &str) -> Option<&'static str> {
    if crate::i18n::english()
        && let Some(notes) = section(CHANGELOG_EN, version)
    {
        return Some(notes);
    }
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
    fn la_version_actual_tiene_notas_en_los_dos_idiomas() {
        let version = crate::state::CURRENT_VERSION;
        assert!(
            section(CHANGELOG, version).is_some_and(|n| !n.is_empty()),
            "falta la sección de esta versión en CHANGELOG.md"
        );
        assert!(
            section(CHANGELOG_EN, version).is_some_and(|n| !n.is_empty()),
            "falta la sección de esta versión en CHANGELOG.en.md"
        );
    }
}
