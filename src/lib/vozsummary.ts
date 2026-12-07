// Resumen de "Mejorar voz" para la tarjeta de la columna Micrófono: una
// etiqueta corta por cada mejora encendida, en el orden en que suenan.
import type { VozPreset, VozSettings } from "./api";
import { presetName } from "./eqpresets";

export interface VozBadge {
  text: string;
  /** Explicación (título al pasar el ratón). */
  title: string;
}

function dbText(tenths: number): string {
  const db = tenths / 10;
  const sign = db > 0 ? "+" : db < 0 ? "−" : "";
  return `${sign}${Math.abs(db).toLocaleString("es", { maximumFractionDigits: 1 })} dB`;
}

export function vozBadges(s: VozSettings, own: VozPreset[] = []): VozBadge[] {
  const badges: VozBadge[] = [];
  if (s.highPass) badges.push({ text: `Filtro ${s.cutoffHz} Hz`, title: `Filtro de graves: quita lo que suena por debajo de ${s.cutoffHz} Hz` });
  if (s.noise > 0) badges.push({ text: `Ruido ${s.noise} %`, title: `Supresión de ruido al ${s.noise} %` });
  for (const block of s.order) {
    if (block === "gate" && s.gate) badges.push({ text: "Puerta", title: `Puerta de ruido: silencia por debajo de −${s.gateDb} dB` });
    if (block === "eq" && s.eq) {
      const name = presetName(s.bands, own);
      badges.push({
        text: name ? `EQ: ${name}` : "EQ personal",
        title: name ? `Ecualizador con el preajuste ${name}` : "Ecualizador con una curva propia",
      });
    }
    if (block === "deEsser" && s.deess) badges.push({ text: "De-esser", title: `De-esser al ${s.deessAmount} %` });
    if (block === "level" && s.level) badges.push({ text: "Nivelar", title: `Nivelar voz al ${s.levelAmount} %` });
  }
  if (s.gain) {
    badges.push(
      s.gainAuto
        ? { text: "Ganancia auto", title: `Ganancia automática hacia −${s.gainTarget} dB` }
        : { text: `Ganancia ${dbText(s.gainDb)}`, title: "Ganancia manual" },
    );
  }
  return badges;
}
