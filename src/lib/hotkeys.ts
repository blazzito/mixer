// Atajo del micrófono: nombres legibles de las teclas (códigos de tecla
// virtual de Windows) y validación igual a la de Rust (state.rs).

import type { MicHotkey, MicHotkeyMode, OsdPosition } from "./api";

export const OSD_POSITIONS: { value: OsdPosition; label: string }[] = [
  { value: "bottomRight", label: "Esquina" },
  { value: "topCenter", label: "Arriba" },
  { value: "bottomCenter", label: "Abajo" },
  { value: "off", label: "No" },
];

export const MODES: { value: MicHotkeyMode; label: string; hint: string }[] = [
  {
    value: "pushToTalk",
    label: "Pulsar para hablar",
    hint: "Silenciado; se abre mientras mantienes el atajo.",
  },
  { value: "toggle", label: "Silenciar / activar", hint: "Cada pulsación cambia el estado." },
  {
    value: "pushToMute",
    label: "Pulsar para silenciar",
    hint: "Abierto; se silencia mientras mantienes el atajo.",
  },
];

const NAMES: Record<number, string> = {
  0x08: "Retroceso",
  0x09: "Tab",
  0x0d: "Enter",
  0x13: "Pausa",
  0x14: "Bloq Mayús",
  0x1b: "Esc",
  0x20: "Espacio",
  0x21: "RePág",
  0x22: "AvPág",
  0x23: "Fin",
  0x24: "Inicio",
  0x25: "←",
  0x26: "↑",
  0x27: "→",
  0x28: "↓",
  0x2c: "Impr Pant",
  0x2d: "Insert",
  0x2e: "Supr",
  0x5d: "Menú",
  0x6a: "Num *",
  0x6b: "Num +",
  0x6d: "Num -",
  0x6e: "Num .",
  0x6f: "Num /",
  0x90: "Bloq Num",
  0x91: "Bloq Despl",
  0xb0: "Pista siguiente",
  0xb1: "Pista anterior",
  0xb2: "Detener",
  0xb3: "Reproducir/Pausa",
  // Signos según el teclado latinoamericano (en el de España algunos cambian;
  // la Ñ es la misma en los dos).
  0xba: "´",
  0xbb: "+",
  0xbc: ",",
  0xbd: "-",
  0xbe: ".",
  0xbf: "}",
  0xc0: "Ñ",
  0xdb: "'",
  0xdc: "|",
  0xdd: "¿",
  0xde: "{",
  0xe2: "<",
};

/** Modificadores y teclas que Rust rechaza (ver `MicHotkey::check`). */
export function isAllowedKey(key: number): boolean {
  return !(
    key <= 0x07 ||
    (key >= 0x10 && key <= 0x12) ||
    key === 0x5b ||
    key === 0x5c ||
    (key >= 0xa0 && key <= 0xa5) ||
    (key >= 0xad && key <= 0xaf) ||
    key === 0xe5 ||
    key >= 0xff
  );
}

export function keyName(key: number): string {
  if ((key >= 0x30 && key <= 0x39) || (key >= 0x41 && key <= 0x5a)) {
    return String.fromCharCode(key);
  }
  if (key >= 0x60 && key <= 0x69) return `Num ${key - 0x60}`;
  if (key >= 0x70 && key <= 0x87) return `F${key - 0x6f}`;
  return NAMES[key] ?? `Tecla ${key}`;
}

export function comboLabel(hotkey: Pick<MicHotkey, "key" | "ctrl" | "alt" | "shift">): string {
  const parts: string[] = [];
  if (hotkey.ctrl) parts.push("Ctrl");
  if (hotkey.alt) parts.push("Alt");
  if (hotkey.shift) parts.push("Shift");
  parts.push(keyName(hotkey.key));
  return parts.join(" + ");
}

/** Una tecla de escritura (letra, número, espacio, teclado numérico…) sola,
 * o con Ctrl+Alt (= AltGr en teclados en español: @, #, €…), deja de
 * escribirse en todas las apps: conviene avisar. */
export function blocksTyping(hotkey: Pick<MicHotkey, "key" | "ctrl" | "alt">): boolean {
  const altGr = hotkey.ctrl && hotkey.alt;
  if ((hotkey.ctrl || hotkey.alt) && !altGr) return false;
  const k = hotkey.key;
  return (
    (k >= 0x30 && k <= 0x5a) ||
    (k >= 0x60 && k <= 0x6f) ||
    k === 0x20 ||
    k === 0x0d ||
    k === 0x08 ||
    k === 0x09 ||
    (k >= 0xba && k <= 0xe2)
  );
}
