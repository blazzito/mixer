import { tr } from "./i18n.svelte";

// Íconos de línea propios (24×24, trazo de 2 px). Solo datos de trazados:
// se dibujan con <path d=...>, nunca como HTML.

/** Engranaje de 8 dientes (calculado una vez). */
function gearPath(): string {
  const points: string[] = [];
  const teeth = 8;
  for (let i = 0; i < teeth * 4; i++) {
    const angle = (i / (teeth * 4)) * Math.PI * 2 - Math.PI / 2;
    const radius = i % 4 === 0 || i % 4 === 1 ? 10 : 7.6;
    points.push(
      `${(12 + radius * Math.cos(angle)).toFixed(2)} ${(12 + radius * Math.sin(angle)).toFixed(2)}`,
    );
  }
  return `M${points.join("L")}z`;
}

export const ICONS = {
  // Canales (deben coincidir con `state::ICONS` en Rust)
  gamepad: [
    "M17.3 5H6.7a4 4 0 0 0-3.96 3.43l-.7 4.9a3 3 0 0 0 5.16 2.27L9 14h6l1.8 1.6a3 3 0 0 0 5.16-2.27l-.7-4.9A4 4 0 0 0 17.3 5z",
    "M6 10h4M8 8v4",
    "M15 11h.01M18 9h.01",
  ],
  chat: ["M21 12a8 8 0 0 1-11.6 7.1L4 20l1-4.6A8 8 0 1 1 21 12z"],
  play: [
    "M7 4.5v15a1 1 0 0 0 1.5.86l12-7.5a1 1 0 0 0 0-1.72l-12-7.5A1 1 0 0 0 7 4.5z",
  ],
  music: [
    "M9 18V6l11-2v12",
    "M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0z",
    "M20 16a3 3 0 1 1-6 0 3 3 0 0 1 6 0z",
  ],
  browser: [
    "M3 5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
    "M3 9h18",
    "M7 6h.01M10 6h.01",
  ],
  video: [
    "M3 7a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
    "M16 10l5-3v10l-5-3",
  ],
  mic: [
    "M9 5a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0z",
    "M5 11a7 7 0 0 0 14 0",
    "M12 18v3",
  ],
  headphones: [
    "M3 18v-6a9 9 0 0 1 18 0v6",
    "M3 15h3a1 1 0 0 1 1 1v4a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1z",
    "M21 15h-3a1 1 0 0 0-1 1v4a1 1 0 0 0 1 1h2a1 1 0 0 0 1-1z",
  ],
  speaker: [
    "M11 5 6 9H3v6h3l5 4z",
    "M15.5 8.5a5 5 0 0 1 0 7",
    "M18.5 5.5a9 9 0 0 1 0 13",
  ],
  star: [
    "M12 3l2.8 5.7 6.2.9-4.5 4.4 1.1 6.2L12 17.3l-5.6 2.9 1.1-6.2L3 9.6l6.2-.9z",
  ],
  bolt: ["M13 2 4 14h7l-1 8 9-12h-7z"],
  globe: [
    "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0z",
    "M3 12h18",
    "M12 3a14 14 0 0 1 0 18 14 14 0 0 1 0-18z",
  ],
  // Interfaz
  sliders: [
    "M4 21v-7M4 10V3M12 21v-9M12 8V3M20 21v-5M20 12V3",
    "M1 14h6M9 8h6M17 16h6",
  ],
  volume: ["M11 5 6 9H3v6h3l5 4z", "M15.5 8.5a5 5 0 0 1 0 7"],
  muted: ["M11 5 6 9H3v6h3l5 4z", "M16 9l6 6M22 9l-6 6"],
  chevron: ["M6 9l6 6 6-6"],
  warning: ["M12 3 22 20H2z", "M12 10v4M12 17h.01"],
  info: ["M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0z", "M12 11v6M12 7.5h.01"],
  bell: ["M6 16V11a6 6 0 0 1 12 0v5l1.5 2h-15z", "M10 20.5a2 2 0 0 0 4 0"],
  close: ["M6 6l12 12M18 6 6 18"],
  gear: [gearPath(), "M15 12a3 3 0 1 1-6 0 3 3 0 0 1 6 0z"],
  plus: ["M12 5v14M5 12h14"],
  minimize: ["M6 12h12"],
  maximize: ["M6.5 6.5h11v11h-11z"],
  restore: ["M8.5 9.5h9v9h-9z", "M6.5 15.5V6.5h9"],
  download: ["M12 4v11M7 10l5 5 5-5", "M5 20h14"],
  monitor: ["M3 5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z", "M8 21h8M12 16v5"],
  app: ["M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z"],
  check: ["M5 12.5l4.5 4.5L19 7"],
  windows: ["M4 5.5 11 4.5v7H4zM13 4.2 20 3v8.5h-7zM4 12.5h7v7l-7-1zM13 12.5h7V21l-7-1.2z"],
  trash: ["M4 7h16", "M10 11v6M14 11v6", "M6 7l1 13h10l1-13", "M9 7V4h6v3"],
  /** Barritas para arrastrar. */
  grip: ["M4 7h16M4 12h16M4 17h16"],
  /** Perilla: el dial de volumen. */
  dial: [
    "M18 13a6 6 0 1 1-12 0 6 6 0 0 1 12 0z",
    "M12 13 9.5 9.5",
    "M12 3v1.5M4.5 6.5l1 1M19.5 6.5l-1 1M2.5 13H4M20 13h1.5",
  ],
  lock: ["M6 11h12v9H6z", "M8.5 11V8a3.5 3.5 0 0 1 7 0v3"],
  micOff: [
    "M9 5a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0z",
    "M5 11a7 7 0 0 0 14 0",
    "M12 18v3",
    "M4 4l16 16",
  ],
} as const satisfies Record<string, readonly string[]>;

export type IconName = keyof typeof ICONS;

export function iconOrDefault(name: string): IconName {
  return name in ICONS ? (name as IconName) : "speaker";
}

/** Íconos que puede elegir un canal, en el orden de `state::ICONS` en Rust. */
export const CHANNEL_ICONS = [
  "gamepad",
  "chat",
  "play",
  "music",
  "browser",
  "video",
  "mic",
  "headphones",
  "speaker",
  "star",
  "bolt",
  "globe",
] as const satisfies readonly IconName[];

const ICON_LABELS: Record<(typeof CHANNEL_ICONS)[number], [es: string, en: string]> = {
  gamepad: ["Mando", "Gamepad"],
  chat: ["Chat", "Chat"],
  play: ["Reproducir", "Play"],
  music: ["Música", "Music"],
  browser: ["Navegador", "Browser"],
  video: ["Video", "Video"],
  mic: ["Micrófono", "Microphone"],
  headphones: ["Auriculares", "Headphones"],
  speaker: ["Altavoz", "Speaker"],
  star: ["Estrella", "Star"],
  bolt: ["Rayo", "Bolt"],
  globe: ["Globo", "Globe"],
};

/** Nombre de un ícono de canal (para lectores de pantalla y el título). */
export function iconLabel(icon: (typeof CHANNEL_ICONS)[number]): string {
  const [es, en] = ICON_LABELS[icon];
  return tr(es, en);
}
