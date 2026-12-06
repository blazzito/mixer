<script lang="ts">
  // Slider vertical: arrastrar o hacer clic en el riel para saltar, rueda =
  // ±2 %, flechas = ±1 %, RePág/AvPág = ±10 %, doble clic = 100 %. Al lado,
  // el medidor de nivel.

  import Meter from "./Meter.svelte";

  let {
    value,
    color,
    level = 0,
    muted = false,
    label,
    onchange,
  }: {
    value: number;
    color: string;
    /** Pico 0..1 (lineal). */
    level?: number;
    /** Silenciado: el relleno pasa a gris. */
    muted?: boolean;
    label: string;
    onchange: (value: number) => void;
  } = $props();

  const WHEEL_STEP = 0.02;
  /** Mitad del alto del tirador: la pista útil empieza y acaba a esa distancia. */
  const INSET = 9;
  const TICKS = [0.25, 0.5, 0.75];

  let track: HTMLDivElement | undefined = $state();
  let dragging = $state(false);

  function set(next: number): void {
    const v = Math.round(Math.min(1, Math.max(0, next)) * 100) / 100;
    if (v !== value) onchange(v);
  }

  function fromPointer(clientY: number): number {
    if (!track) return value;
    const rect = track.getBoundingClientRect();
    const usable = rect.height - 2 * INSET;
    return usable > 0 ? 1 - (clientY - rect.top - INSET) / usable : value;
  }

  function onpointerdown(e: PointerEvent): void {
    if (e.button !== 0 || !track) return;
    track.setPointerCapture(e.pointerId);
    track.focus();
    dragging = true;
    set(fromPointer(e.clientY));
  }

  function onpointermove(e: PointerEvent): void {
    if (dragging) set(fromPointer(e.clientY));
  }

  function onpointerup(): void {
    dragging = false;
  }

  function onkeydown(e: KeyboardEvent): void {
    const steps: Record<string, number> = {
      ArrowUp: 0.01,
      ArrowRight: 0.01,
      ArrowDown: -0.01,
      ArrowLeft: -0.01,
      PageUp: 0.1,
      PageDown: -0.1,
      Home: -1,
      End: 1,
    };
    const step = steps[e.key];
    if (step === undefined) return;
    e.preventDefault();
    set(value + step);
  }

  // La rueda necesita un listener no pasivo para poder cancelar el scroll.
  $effect(() => {
    const element = track;
    if (!element) return;
    const onwheel = (e: WheelEvent) => {
      e.preventDefault();
      if (e.deltaY !== 0) set(value + (e.deltaY < 0 ? WHEEL_STEP : -WHEEL_STEP));
    };
    element.addEventListener("wheel", onwheel, { passive: false });
    return () => element.removeEventListener("wheel", onwheel);
  });
</script>

<div
  bind:this={track}
  class="track"
  class:dragging
  class:muted
  style:--value={value}
  style:--color={color}
  role="slider"
  tabindex="0"
  aria-label={label}
  aria-orientation="vertical"
  aria-valuemin={0}
  aria-valuemax={100}
  aria-valuenow={Math.round(value * 100)}
  aria-valuetext="{Math.round(value * 100)} %"
  {onpointerdown}
  {onpointermove}
  {onpointerup}
  onpointercancel={onpointerup}
  {onkeydown}
  ondblclick={() => set(1)}
>
  {#each TICKS as tick (tick)}
    <span class="tick" style:--at={tick}></span>
    <span class="tick-label" style:--at={tick} aria-hidden="true">{tick * 100}</span>
  {/each}
  <div class="rail"></div>
  <div class="fill"></div>
  <div class="meter"><Meter {level} /></div>
  <div class="thumb">
    {#if dragging}
      <span class="tooltip">{Math.round(value * 100)}%</span>
    {/if}
  </div>
</div>

<style>
  .track {
    --thumb-h: 18px;
    --rail-w: 10px;
    /* Distancia vertical útil (el tirador no se sale por los extremos). */
    --span: calc(100% - var(--thumb-h));
    position: relative;
    width: 64px;
    height: 100%;
    cursor: pointer;
    touch-action: none;
    outline: none;
    border-radius: 8px;
  }

  .track:focus-visible {
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--color) 60%, transparent);
  }

  .rail,
  .fill {
    position: absolute;
    left: 50%;
    width: var(--rail-w);
    transform: translateX(-50%);
    border-radius: calc(var(--rail-w) / 2);
  }

  .rail {
    top: calc(var(--thumb-h) / 2);
    bottom: calc(var(--thumb-h) / 2);
    background: rgb(255 255 255 / 0.06);
  }

  /* Relleno del color del canal, más claro arriba y con un brillo leve. */
  .fill {
    bottom: calc(var(--thumb-h) / 2);
    height: calc(var(--value) * var(--span));
    background: linear-gradient(
      to top,
      var(--color),
      color-mix(in srgb, var(--color) 70%, white)
    );
    box-shadow: 0 0 10px color-mix(in srgb, var(--color) 35%, transparent);
  }

  /* Marcas tenues a la izquierda del riel en 25, 50 y 75 %. */
  .tick {
    position: absolute;
    right: calc(50% + var(--rail-w) / 2 + 5px);
    bottom: calc(var(--thumb-h) / 2 + var(--at) * var(--span));
    width: 6px;
    height: 1px;
    background: rgb(255 255 255 / 0.16);
  }

  /* Medidor pegado a la derecha del riel. */
  /* Silenciado: relleno gris, sin brillo, y la línea del tirador también gris. */
  .muted .fill {
    background: linear-gradient(to top, var(--muted-fill), var(--muted-fill-light));
    box-shadow: none;
  }

  .muted .thumb::after {
    background: var(--muted-fill-light);
  }

  .tick-label {
    position: absolute;
    right: calc(50% + var(--rail-w) / 2 + 14px);
    bottom: calc(var(--thumb-h) / 2 + var(--at) * var(--span));
    color: rgb(255 255 255 / 0.28);
    font-size: 9px;
    font-variant-numeric: tabular-nums;
    line-height: 1;
    transform: translateY(50%);
    pointer-events: none;
  }

  .meter {
    position: absolute;
    left: calc(50% + var(--rail-w) / 2 + 3px);
    top: calc(var(--thumb-h) / 2);
    bottom: calc(var(--thumb-h) / 2);
  }

  /* Tirador tipo fader de consola: tapa clara con una línea del color del canal. */
  .thumb {
    position: absolute;
    left: 50%;
    bottom: calc(var(--value) * var(--span));
    width: 36px;
    height: var(--thumb-h);
    border-radius: 4px;
    background: linear-gradient(to bottom, var(--thumb-top), var(--thumb-bottom));
    box-shadow:
      0 2px 6px rgb(0 0 0 / 0.5),
      inset 0 -1px 0 rgb(0 0 0 / 0.18);
    transform: translateX(-50%);
    pointer-events: none;
    transition: transform 120ms ease;
  }

  .thumb::after {
    content: "";
    position: absolute;
    left: 7px;
    right: 7px;
    top: 50%;
    height: 2px;
    border-radius: 1px;
    background: var(--color);
    transform: translateY(-50%);
  }

  .track:hover .thumb,
  .dragging .thumb {
    transform: translateX(-50%) scale(1.1);
  }

  /* Cambios sin arrastrar (rueda, teclado, clic, escribir el valor). */
  .track:not(.dragging) .thumb {
    transition:
      transform 120ms ease,
      bottom 120ms ease;
  }

  .track:not(.dragging) .fill {
    transition: height 120ms ease;
  }

  .tooltip {
    position: absolute;
    right: calc(100% + 10px);
    top: 50%;
    padding: var(--space-1) var(--space-2);
    border-radius: 4px;
    background: var(--tooltip-bg);
    color: var(--text);
    font-size: 11px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    transform: translateY(-50%) scale(0.91);
    box-shadow: 0 2px 6px rgb(0 0 0 / 0.4);
  }

  @media (prefers-reduced-motion: reduce) {
    .thumb,
    .fill,
    .track:not(.dragging) .thumb,
    .track:not(.dragging) .fill {
      transition: none;
    }
  }
</style>
