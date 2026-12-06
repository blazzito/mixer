// Duraciones de las animaciones hechas en JavaScript (flip, aterrizaje de las
// apps, scroll): 0 si Windows tiene activado "reducir movimiento".

const query =
  typeof matchMedia === "function" ? matchMedia("(prefers-reduced-motion: reduce)") : null;

export function reducedMotion(): boolean {
  return query?.matches ?? false;
}

export function motionMs(ms: number): number {
  return reducedMotion() ? 0 : ms;
}
