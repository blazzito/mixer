//! Idioma de Mixer: español o inglés.
//!
//! El ajuste puede ser "Automático" (el idioma de Windows: español si el
//! preferido del usuario es español, si no inglés), "Español" o "English".
//! El idioma en uso vive en un atómico: cualquier hilo lo lee sin esperar.
//!
//! Los textos se escriben en los dos idiomas donde se usan, con [`tr!`]
//! (fijos) y [`trf!`] (con valores, como `format!`): así nunca falta una
//! traducción y se revisan leyendo el código.

use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

/// Lo que elige el usuario en Configuración > General.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Language {
    /// El de Windows.
    #[default]
    Auto,
    Es,
    En,
}

/// Evento para todas las ventanas: cambió el idioma en uso ("es" o "en").
pub const LANGUAGE_CHANGED: &str = "language-changed";

static ENGLISH: AtomicBool = AtomicBool::new(false);

/// ¿Está Mixer en inglés ahora?
pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// "es" o "en": el idioma en uso, para la interfaz.
pub fn code() -> &'static str {
    if english() { "en" } else { "es" }
}

/// Pone el idioma en uso según el ajuste. Devuelve si cambió.
pub fn set(language: Language) -> bool {
    let english = resolve(language, windows_languages().as_deref());
    ENGLISH.swap(english, Ordering::Relaxed) != english
}

/// ¿Inglés? Con "Automático", según la lista de idiomas preferidos de
/// Windows (el primero manda); sin lista, español.
fn resolve(language: Language, windows: Option<&[String]>) -> bool {
    match language {
        Language::Es => false,
        Language::En => true,
        Language::Auto => windows
            .and_then(|list| list.iter().find(|l| !l.trim().is_empty()))
            .is_some_and(|first| !first.trim().to_ascii_lowercase().starts_with("es")),
    }
}

/// Idiomas preferidos del usuario en Windows ("es-CO", "en-US"…), del
/// primero al último. Solo lectura del registro del usuario.
fn windows_languages() -> Option<Vec<String>> {
    let hkcu = windows_registry::CURRENT_USER;
    let profile = hkcu
        .open(r"Control Panel\International\User Profile")
        .ok()
        .and_then(|k| k.get_multi_string("Languages").ok())
        .filter(|list| !list.is_empty());
    profile.or_else(|| {
        hkcu.open(r"Control Panel\International")
            .ok()
            .and_then(|k| k.get_string("LocaleName").ok())
            .map(|locale| vec![locale])
    })
}

/// El texto en el idioma en uso: `tr!("Español", "English")`.
#[macro_export]
macro_rules! tr {
    ($es:expr, $en:expr $(,)?) => {
        if $crate::i18n::english() { $en } else { $es }
    };
}

/// Como [`tr!`] pero con valores, igual que `format!` (los dos textos
/// pueden usar las mismas variables): `trf!("Hola {name}", "Hi {name}")`.
#[macro_export]
macro_rules! trf {
    ($es:literal, $en:literal $(, $args:expr)* $(,)?) => {
        if $crate::i18n::english() {
            format!($en $(, $args)*)
        } else {
            format!($es $(, $args)*)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn langs(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn automatico_sigue_el_idioma_de_windows() {
        assert!(!resolve(Language::Auto, Some(&langs(&["es-CO", "en-US"]))));
        assert!(!resolve(Language::Auto, Some(&langs(&["ES-es"]))));
        assert!(resolve(Language::Auto, Some(&langs(&["en-US", "es-CO"]))));
        assert!(resolve(Language::Auto, Some(&langs(&["fr-FR"]))));
        assert!(!resolve(Language::Auto, Some(&langs(&["", "es-MX"]))));
        assert!(!resolve(Language::Auto, None), "sin lista: español");
    }

    #[test]
    fn elegido_a_mano_manda() {
        let en = langs(&["en-US"]);
        assert!(!resolve(Language::Es, Some(&en)));
        assert!(resolve(Language::En, None));
    }
}
