<script lang="ts">
  // Medidor de nivel: barra fina con degradado verde -> amarillo -> rojo,
  // subida rápida y bajada lenta (no tiembla) y una marca de pico que se
  // queda un momento en el máximo y luego cae despacio.
  import { onDestroy } from "svelte";
  import { reducedMotion } from "./motion";

  let { level }: { /** Pico 0..1 lineal, ya con el volumen aplicado. */ level: number } = $props();

  const ATTACK_MS = 30;
  const RELEASE_MS = 300;
  const PEAK_HOLD_MS = 800;
  /** Caída de la marca de pico, en fracción de la altura por segundo. */
  const PEAK_FALL_PER_S = 0.5;
  const EPSILON = 0.002;

  let shown = $state(0);
  let peak = $state(0);
  let peakAt = 0;
  let last = 0;
  let frame = 0;

  // Escala lineal, como el mezclador de Windows: con el canal al 40 % la
  // barra no pasa del 40 %, en línea con el slider.
  const target = $derived(Math.min(1, Math.max(0, level)));

  function step(now: number): void {
    const dt = last === 0 ? 16 : Math.min(100, now - last);
    last = now;
    const goal = target;
    if (reducedMotion()) {
      shown = goal;
    } else {
      const tau = goal > shown ? ATTACK_MS : RELEASE_MS;
      shown += (goal - shown) * (1 - Math.exp(-dt / tau));
    }
    if (shown >= peak) {
      peak = shown;
      peakAt = now;
    } else if (now - peakAt > PEAK_HOLD_MS) {
      peak = Math.max(shown, peak - (PEAK_FALL_PER_S * dt) / 1000);
    }
    if (goal > EPSILON || shown > EPSILON || peak > EPSILON) {
      frame = requestAnimationFrame(step);
    } else {
      shown = 0;
      peak = 0;
      frame = 0;
      last = 0;
    }
  }

  // Cuando llega un nivel nuevo y el bucle está parado, se arranca.
  $effect(() => {
    if (target > EPSILON && frame === 0) {
      last = 0;
      frame = requestAnimationFrame(step);
    }
  });

  onDestroy(() => cancelAnimationFrame(frame));
</script>

<div class="meter" style:--level={shown} style:--peak={peak} aria-hidden="true">
  <div class="fill"></div>
  {#if peak > EPSILON}
    <div class="peak"></div>
  {/if}
</div>

<style>
  /* Sin fondo: sin audio no se ve nada (no parece otro slider). */
  .meter {
    position: relative;
    width: 4px;
    height: 100%;
  }

  /* El degradado ocupa toda la altura y se recorta al nivel: así cada color
     queda en su zona (verde hasta 70 %, amarillo hasta 90 %, rojo arriba). */
  .fill {
    position: absolute;
    inset: 0;
    border-radius: 2px;
    background: linear-gradient(
      to top,
      var(--meter) 0%,
      var(--meter) 66%,
      var(--meter-mid) 74%,
      var(--meter-mid) 87%,
      var(--danger) 93%
    );
    clip-path: inset(calc((1 - var(--level)) * 100%) 0 0 0 round 2px);
  }

  .peak {
    position: absolute;
    left: -1px;
    right: -1px;
    bottom: calc(var(--peak) * 100%);
    height: 2px;
    border-radius: 1px;
    background: rgb(255 255 255 / 0.75);
  }
</style>
