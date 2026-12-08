// Preajustes del ecualizador de "Mejorar voz" (PRESETS) y de "Mejorar
// sonido" (SOUND_PRESETS). Cada uno cambia solo algunas
// de las 8 bandas del ecualizador plano (las demás quedan planas).
// Valores en dB y Q "normales"; se pasan a décimas y centésimas al aplicarlos.
import type { BandShape, VozBand } from "./api";

type Change = [slot: number, shape: BandShape, hz: number, db: number, q: number];

export interface EqPreset {
  name: string;
  /** Para qué sirve (título del botón). */
  hint: string;
  bands: VozBand[];
}

/** Las 8 bandas planas (igual que FLAT_BANDS en voz/dsp/src/settings.rs). */
export const FLAT: VozBand[] = (
  [
    ["lowShelf", 100],
    ["peak", 200],
    ["peak", 400],
    ["peak", 800],
    ["peak", 1600],
    ["peak", 3200],
    ["peak", 6400],
    ["highShelf", 10000],
  ] as const
).map(([shape, hz]) => ({ on: true, shape, hz, db: 0, q: 100 }));

function preset(name: string, hint: string, changes: Change[]): EqPreset {
  const bands = FLAT.map((b) => ({ ...b }));
  for (const [slot, shape, hz, db, q] of changes) {
    bands[slot] = { on: true, shape, hz, db: Math.round(db * 10), q: Math.round(q * 100) };
  }
  return { name, hint, bands };
}

export const PRESETS: EqPreset[] = [
  preset("Plano", "Sin cambios", []),
  preset("Natural", "Un toque de claridad, casi sin notarse", [
    [1, "peak", 250, -1, 1],
    [5, "peak", 3200, 1.5, 1],
    [7, "highShelf", 10000, 1, 0.71],
  ]),
  preset("Voz clara", "Menos encierro y más presencia: se entiende mejor", [
    [0, "lowShelf", 120, -2, 0.71],
    [2, "peak", 350, -3, 1.2],
    [5, "peak", 3000, 3.5, 1.1],
    [6, "peak", 6500, -1.5, 3],
    [7, "highShelf", 10000, 2.5, 0.71],
  ]),
  preset("Voz grave", "Más cuerpo para voces delgadas", [
    [0, "lowShelf", 130, 3.5, 0.71],
    [1, "peak", 220, 1.5, 1],
    [2, "peak", 450, -1.5, 1.2],
    [5, "peak", 3200, 1, 1],
  ]),
  preset("Estudio", "Equilibrada, como un micrófono de estudio", [
    [0, "lowShelf", 100, 1, 0.71],
    [2, "peak", 350, -2, 1.2],
    [5, "peak", 3000, 2, 1],
    [6, "peak", 6500, -1, 3],
    [7, "highShelf", 12000, 2, 0.71],
  ]),
  preset("Limpia", "Quita el sonido turbio de los medios graves", [
    [1, "peak", 250, -3, 1],
    [2, "peak", 500, -2, 1.2],
    [5, "peak", 3000, 1.5, 1],
  ]),
  preset("Medios potenciados", "Voz al frente, que se oiga sobre la música o el juego", [
    [3, "peak", 1000, 3, 0.8],
    [4, "peak", 2000, 2, 1],
  ]),
  preset("Brillante", "Más agudos y aire", [
    [2, "peak", 300, -1, 1],
    [5, "peak", 3500, 2.5, 1],
    [7, "highShelf", 10000, 4, 0.71],
  ]),
  preset("Cálida", "Más graves, agudos suaves", [
    [0, "lowShelf", 150, 2.5, 0.71],
    [1, "peak", 300, 1, 1],
    [5, "peak", 3000, -1, 1],
    [7, "highShelf", 10000, -1.5, 0.71],
  ]),
  preset("Podcast", "Cercana y clara, para hablar mucho rato", [
    [0, "lowShelf", 100, 1.5, 0.71],
    [1, "peak", 250, -2, 1],
    [2, "peak", 500, -1.5, 1.2],
    [5, "peak", 2500, 2, 1],
    [6, "peak", 7000, -2, 4],
    [7, "highShelf", 12000, 1.5, 0.71],
  ]),
  preset("Radio", "Voz de locutor: graves marcados y mucha presencia", [
    [0, "lowShelf", 120, 3, 0.71],
    [2, "peak", 400, -3, 1.2],
    [3, "peak", 1000, 1, 1],
    [5, "peak", 3000, 4, 1],
    [6, "peak", 7000, -3, 3],
    [7, "highShelf", 12000, 2, 0.71],
  ]),
  preset("Quitar nasal", "Baja el sonido de nariz tapada", [
    [3, "peak", 900, -4, 2],
    [4, "peak", 1800, -2, 1.5],
    [5, "peak", 3200, 1, 1],
  ]),
  preset("Micro de diadema", "Le devuelve el cuerpo a los micrófonos de audífonos", [
    [0, "lowShelf", 150, 4, 0.71],
    [1, "peak", 300, 1.5, 1],
    [5, "peak", 2500, -1.5, 1],
    [6, "peak", 5000, -1, 1.5],
    [7, "highShelf", 10000, -1, 0.71],
  ]),
  preset("Micro de portátil", "Menos sonido de caja y más claridad", [
    [0, "lowShelf", 150, 3, 0.71],
    [2, "peak", 400, -2, 1.2],
    [3, "peak", 1000, -1.5, 2],
    [5, "peak", 3000, 2, 1],
    [6, "peak", 7000, -2, 3],
    [7, "highShelf", 10000, 1, 0.71],
  ]),
];

/** Para una salida (auriculares, altavoces): lo que suena, no la voz. */
export const SOUND_PRESETS: EqPreset[] = [
  preset("Plano", "Sin cambios", []),
  preset("Más graves", "Un refuerzo de graves que se nota sin retumbar", [
    [0, "lowShelf", 100, 5, 0.71],
  ]),
  preset("Graves potentes", "Mucho cuerpo para música electrónica o acción", [
    [0, "lowShelf", 80, 8, 0.71],
    [1, "peak", 220, -1, 1],
  ]),
  preset("Voces claras", "Diálogos y voces al frente: se entienden mejor", [
    [1, "peak", 250, -2, 1],
    [4, "peak", 1600, 1.5, 1],
    [5, "peak", 3000, 3, 1],
  ]),
  preset("Pasos en juegos", "Menos explosiones y más detalle para oír pasos", [
    [0, "lowShelf", 100, -3, 0.71],
    [5, "peak", 3200, 4, 1.2],
    [6, "peak", 6000, 3, 1.5],
  ]),
  preset("Música", "Graves y agudos realzados, medios un poco atrás", [
    [0, "lowShelf", 100, 4, 0.71],
    [3, "peak", 800, -1.5, 0.8],
    [7, "highShelf", 10000, 3, 0.71],
  ]),
  preset("Películas", "Más impacto en los graves y diálogos claros", [
    [0, "lowShelf", 90, 3, 0.71],
    [4, "peak", 2000, 2, 1],
    [7, "highShelf", 10000, 1, 0.71],
  ]),
  preset("Noche", "Sin graves que retumben ni agudos chillones", [
    [0, "lowShelf", 100, -4, 0.71],
    [7, "highShelf", 8000, -2, 0.71],
  ]),
  preset("Agudos suaves", "Para auriculares que suenan chillones", [
    [6, "peak", 6400, -2, 1.5],
    [7, "highShelf", 10000, -4, 0.71],
  ]),
  preset("Más brillo", "Más agudos y detalle para un sonido apagado", [
    [5, "peak", 3200, 1.5, 1],
    [7, "highShelf", 10000, 4, 0.71],
  ]),
];

export function sameBands(a: VozBand[], b: VozBand[]): boolean {
  return (
    a.length === b.length &&
    a.every((x, i) => {
      const y = b[i];
      return x.on === y.on && x.shape === y.shape && x.hz === y.hz && x.db === y.db && x.q === y.q;
    })
  );
}

/** Nombre del preajuste que coincide con `bands` (de los de Mixer o de
 * los propios, que llevan ★), o null si es una curva sin guardar. */
export function presetName(
  bands: VozBand[],
  own: { name: string; bands: VozBand[] }[] = [],
  builtInList: EqPreset[] = PRESETS,
): string | null {
  const builtIn = builtInList.find((p) => sameBands(p.bands, bands));
  if (builtIn) return builtIn.name;
  const mine = own.find((p) => sameBands(p.bands, bands));
  return mine ? `★ ${mine.name}` : null;
}
