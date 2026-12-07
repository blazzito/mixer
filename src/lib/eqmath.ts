// Curva del ecualizador de "Mejorar voz", calculada igual que en el efecto
// (biquads del "Audio EQ Cookbook" de R. Bristow-Johnson, voz/dsp/filter.rs).
// Solo para dibujar: lo que suena lo calcula el efecto.
import type { BandShape, VozBand } from "./api";

const RATE = 48_000;

interface Coeffs {
  b0: number;
  b1: number;
  b2: number;
  a1: number;
  a2: number;
}

export function hasGain(shape: BandShape): boolean {
  return shape === "peak" || shape === "lowShelf" || shape === "highShelf";
}

function coeffs(shape: BandShape, freq: number, gainDb: number, q: number): Coeffs | null {
  if (!(freq > 0 && freq < RATE * 0.49 && q > 0)) return null;
  const w0 = (2 * Math.PI * freq) / RATE;
  const cos = Math.cos(w0);
  const alpha = Math.sin(w0) / (2 * q);
  const a = 10 ** (gainDb / 40);
  let b0: number, b1: number, b2: number, a0: number, a1: number, a2: number;
  switch (shape) {
    case "peak":
      [b0, b1, b2, a0, a1, a2] = [1 + alpha * a, -2 * cos, 1 - alpha * a, 1 + alpha / a, -2 * cos, 1 - alpha / a];
      break;
    case "lowShelf": {
      const s = 2 * Math.sqrt(a) * alpha;
      b0 = a * (a + 1 - (a - 1) * cos + s);
      b1 = 2 * a * (a - 1 - (a + 1) * cos);
      b2 = a * (a + 1 - (a - 1) * cos - s);
      a0 = a + 1 + (a - 1) * cos + s;
      a1 = -2 * (a - 1 + (a + 1) * cos);
      a2 = a + 1 + (a - 1) * cos - s;
      break;
    }
    case "highShelf": {
      const s = 2 * Math.sqrt(a) * alpha;
      b0 = a * (a + 1 + (a - 1) * cos + s);
      b1 = -2 * a * (a - 1 + (a + 1) * cos);
      b2 = a * (a + 1 + (a - 1) * cos - s);
      a0 = a + 1 - (a - 1) * cos + s;
      a1 = 2 * (a - 1 - (a + 1) * cos);
      a2 = a + 1 - (a - 1) * cos - s;
      break;
    }
    case "lowCut":
      [b0, b1, b2, a0, a1, a2] = [(1 + cos) / 2, -(1 + cos), (1 + cos) / 2, 1 + alpha, -2 * cos, 1 - alpha];
      break;
    case "highCut":
      [b0, b1, b2, a0, a1, a2] = [(1 - cos) / 2, 1 - cos, (1 - cos) / 2, 1 + alpha, -2 * cos, 1 - alpha];
      break;
  }
  return { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 };
}

function magnitudeDb(c: Coeffs, freq: number): number {
  const w = (2 * Math.PI * freq) / RATE;
  const [c1, s1, c2, s2] = [Math.cos(w), -Math.sin(w), Math.cos(2 * w), -Math.sin(2 * w)];
  const nr = c.b0 + c.b1 * c1 + c.b2 * c2;
  const ni = c.b1 * s1 + c.b2 * s2;
  const dr = 1 + c.a1 * c1 + c.a2 * c2;
  const di = c.a1 * s1 + c.a2 * s2;
  return 10 * Math.log10((nr * nr + ni * ni) / (dr * dr + di * di));
}

/** Respuesta (dB) de una banda en `freq`; 0 si está apagada. */
export function bandDb(band: VozBand, freq: number): number {
  if (!band.on || (hasGain(band.shape) && band.db === 0)) return 0;
  const c = coeffs(band.shape, Math.min(band.hz, RATE * 0.45), hasGain(band.shape) ? band.db / 10 : 0, band.q / 100);
  return c ? magnitudeDb(c, freq) : 0;
}

/** Respuesta (dB) de todas las bandas en `freq`. */
export function curveDb(bands: VozBand[], freq: number): number {
  return bands.reduce((sum, b) => sum + bandDb(b, freq), 0);
}

/** Frecuencias de 20 Hz a 20 kHz repartidas en escala logarítmica. */
export function logFreqs(count: number): number[] {
  return Array.from({ length: count }, (_, i) => 20 * 1000 ** (i / (count - 1)));
}
