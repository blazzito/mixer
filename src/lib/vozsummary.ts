// Resumen de "Mejorar voz" para la tarjeta de la columna Micrófono: una
// etiqueta corta por cada mejora encendida, en el orden en que suenan.
import type { VozPreset, VozSettings } from "./api";
import { presetName } from "./eqpresets";
import { locale, tr } from "./i18n.svelte";

export interface VozBadge {
  text: string;
  /** Explicación (título al pasar el ratón). */
  title: string;
}

function dbText(tenths: number): string {
  const db = tenths / 10;
  const sign = db > 0 ? "+" : db < 0 ? "−" : "";
  return `${sign}${Math.abs(db).toLocaleString(locale(), { maximumFractionDigits: 1 })} dB`;
}

export function vozBadges(s: VozSettings, own: VozPreset[] = []): VozBadge[] {
  const badges: VozBadge[] = [];
  if (s.highPass)
    badges.push({
      text: tr(`Filtro ${s.cutoffHz} Hz`, `Cut ${s.cutoffHz} Hz`),
      title: tr(
        `Filtro de graves: quita lo que suena por debajo de ${s.cutoffHz} Hz`,
        `Low cut: removes what sounds below ${s.cutoffHz} Hz`,
      ),
    });
  if (s.noise > 0)
    badges.push({
      text: tr(`Ruido ${s.noise} %`, `Noise ${s.noise}%`),
      title: tr(`Supresión de ruido al ${s.noise} %`, `Noise suppression at ${s.noise}%`),
    });
  for (const block of s.order) {
    if (block === "gate" && s.gate)
      badges.push({
        text: tr("Puerta", "Gate"),
        title: tr(`Puerta de ruido: silencia por debajo de −${s.gateDb} dB`, `Noise gate: silences below −${s.gateDb} dB`),
      });
    if (block === "eq" && s.eq) {
      const name = presetName(s.bands, own);
      badges.push({
        text: name ? `EQ: ${name}` : tr("EQ personal", "Custom EQ"),
        title: name
          ? tr(`Ecualizador con el preajuste ${name}`, `Equalizer with the ${name} preset`)
          : tr("Ecualizador con una curva propia", "Equalizer with your own curve"),
      });
    }
    if (block === "deEsser" && s.deess)
      badges.push({ text: "De-esser", title: tr(`De-esser al ${s.deessAmount} %`, `De-esser at ${s.deessAmount}%`) });
    if (block === "level" && s.level)
      badges.push({
        text: tr("Nivelar", "Level"),
        title: tr(`Nivelar voz al ${s.levelAmount} %`, `Voice leveling at ${s.levelAmount}%`),
      });
  }
  if (s.gain) {
    badges.push(
      s.gainAuto
        ? {
            text: tr("Ganancia auto", "Auto gain"),
            title: tr(`Ganancia automática hacia −${s.gainTarget} dB`, `Automatic gain toward −${s.gainTarget} dB`),
          }
        : { text: tr(`Ganancia ${dbText(s.gainDb)}`, `Gain ${dbText(s.gainDb)}`), title: tr("Ganancia manual", "Manual gain") },
    );
  }
  return badges;
}
