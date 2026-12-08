// Idioma de la interfaz: español o inglés (lo decide Rust; con
// "Automático", según el idioma de Windows). Cada ventana lo recibe con su
// estado y con el evento "language-changed".
//
// Los textos se escriben en los dos idiomas donde se usan:
//   tr("Configuración", "Settings")
//   tr(`Salida de ${name}`, `Output of ${name}`)
// Así nunca falta una traducción. `tr` lee un estado reactivo: al cambiar
// de idioma, todo lo que lo usa se vuelve a dibujar.

export type LanguageCode = "es" | "en";

class I18n {
  english = $state(false);
}

export const i18n = new I18n();

/** El texto en el idioma en uso. */
export function tr(es: string, en: string): string {
  return i18n.english ? en : es;
}

/** Idioma para formatear números ("es" o "en"). */
export function locale(): LanguageCode {
  return i18n.english ? "en" : "es";
}

export function setLanguage(code: string | null | undefined): void {
  const english = code === "en";
  i18n.english = english;
  document.documentElement.lang = english ? "en" : "es";
}
