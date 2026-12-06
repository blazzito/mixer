<script lang="ts">
  // Slider vertical: arrastrar o hacer clic en la pista, rueda = ±2 %,
  // flechas = ±1 %, RePág/AvPág = ±10 %. Al lado, el medidor de nivel.

  let {
    value,
    color,
    level = 0,
    label,
    onchange,
  }: {
    value: number;
    color: string;
    /** Pico 0..1 (lineal). */
    level?: number;
    label: string;
    onchange: (value: number) => void;
  } = $props();

  const WHEEL_STEP = 0.02;
  /** Mitad del alto del thumb: la pista útil empieza y acaba a esa distancia. */
  const INSET = 6;
  /** El medidor muestra de -60 dB a 0 dB, como los medidores habituales. */
  const METER_FLOOR_DB = -60;

  let track: HTMLDivElement | undefined = $state();
  let dragging = $state(false);

  const meter = $derived(
    level > 0 ? Math.min(1, Math.max(0, 1 - (20 * Math.log10(level)) / METER_FLOOR_DB)) : 0,
  );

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
  style:--value={value}
  style:--meter={meter}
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
>
  <div class="rail"><div class="fill"></div></div>
  <div class="meter"><div class="meter-fill"></div></div>
  <div class="thumb"></div>
</div>

<style>
  .track {
    --thumb-h: 12px;
    position: relative;
    width: 56px;
    height: 100%;
    cursor: pointer;
    touch-action: none;
    outline: none;
    border-radius: 6px;
  }

  .track:focus-visible {
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--color) 60%, transparent);
  }

  .rail {
    position: absolute;
    left: 50%;
    top: calc(var(--thumb-h) / 2);
    bottom: calc(var(--thumb-h) / 2);
    width: 6px;
    transform: translateX(-50%);
    border-radius: 3px;
    background: #171b20;
    overflow: hidden;
  }

  .fill {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: calc(var(--value) * 100%);
    background: var(--color);
  }

  .meter {
    position: absolute;
    left: calc(50% + 9px);
    top: calc(var(--thumb-h) / 2);
    bottom: calc(var(--thumb-h) / 2);
    width: 3px;
    border-radius: 2px;
    background: #171b20;
    overflow: hidden;
  }

  .meter-fill {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: calc(var(--meter) * 100%);
    background: var(--meter-color, #2dd4a8);
    transition: height 80ms linear;
  }

  .thumb {
    position: absolute;
    left: 50%;
    bottom: calc(var(--value) * (100% - var(--thumb-h)));
    width: 30px;
    height: var(--thumb-h);
    transform: translateX(-50%);
    border-radius: 3px;
    background: #fff;
    box-shadow: 0 1px 4px rgb(0 0 0 / 0.5);
    pointer-events: none;
  }

  .track:hover .thumb,
  .dragging .thumb {
    box-shadow:
      0 1px 4px rgb(0 0 0 / 0.5),
      0 0 0 3px color-mix(in srgb, var(--color) 35%, transparent);
  }
</style>
