<script lang="ts">
  // Editor grande del ecualizador de "Mejorar voz" (dentro del panel de la
  // tuerca) y de "Mejorar sonido" (`kind = "sound"`: sus preajustes, sus
  // preajustes propios y sin "Escucharme"): gráfica con un punto por banda
  // que se arrastra, preajustes,
  // "Tono rápido" (graves, medios y agudos de una vez) y una tarjeta por banda
  // con sus números exactos.
  //
  // Las bandas llegan de VozPanel; cada cambio se devuelve con `onchange`
  // (VozPanel lo manda a Rust, que lo valida y acota). Detrás de la curva,
  // "Tu voz ahora": el espectro de lo que le llega al ecualizador.
  import type { BandShape, VozBand, VozPreset } from "./api";
  import { FLAT, PRESETS, SOUND_PRESETS, sameBands } from "./eqpresets";
  import { bandDb, curveDb, hasGain, logFreqs } from "./eqmath";
  import { locale, tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import { mixer } from "./mixer.svelte";

  let {
    bands,
    on,
    spectrum,
    presets,
    onchange,
    onback,
    kind = "voz",
  }: {
    bands: VozBand[];
    /** Interruptor del bloque ecualizador. */
    on: boolean;
    /** dBFS en 64 bandas de 20 Hz a 20 kHz, o null sin medidores. */
    spectrum: number[] | null;
    /** Preajustes propios. */
    presets: VozPreset[];
    onchange: (patch: { bands?: VozBand[]; eq?: boolean }) => void;
    onback: () => void;
    /** De qué efecto es: cambia los preajustes y el botón de volver. */
    kind?: "voz" | "sound";
  } = $props();

  const sound = $derived(kind === "sound");
  const builtIn = $derived(sound ? SOUND_PRESETS : PRESETS);

  const HZ = { min: 20, max: 20_000 };
  const DB_MAX = 15; // Rust acota cada banda a ±15 dB.
  const Q = { min: 0.3, max: 10 };
  const COLORS = ["#9ca3af", "#f59e0b", "#2dd4bf", "#818cf8", "#f472b6", "#38bdf8", "#f87171", "#a3e635"];
  // El texto se lee al dibujar: cambia con el idioma.
  const SHAPES: { shape: BandShape; readonly text: string }[] = [
    { shape: "lowCut", get text() { return tr("Paso alto", "High-pass"); } },
    { shape: "lowShelf", get text() { return tr("Graves (estante)", "Low shelf"); } },
    { shape: "peak", get text() { return tr("Campana", "Bell"); } },
    { shape: "highShelf", get text() { return tr("Agudos (estante)", "High shelf"); } },
    { shape: "highCut", get text() { return tr("Paso bajo", "Low-pass"); } },
  ];
  const GRID_HZ = [20, 50, 100, 200, 500, 1000, 2000, 5000, 10_000, 20_000];
  const GRID_DB = [12, 6, 0, -6, -12];
  const ZONES = [
    { name: "Graves", from: 20, to: 250 },
    { name: "Medios", from: 250, to: 2000 },
    { name: "Agudos", from: 2000, to: 20_000 },
  ];
  /** Nombre de una zona de "Tono rápido" en el idioma en uso. */
  function zoneName(zone: (typeof ZONES)[number]): string {
    switch (zone.name) {
      case "Graves":
        return tr("Graves", "Lows");
      case "Medios":
        return tr("Medios", "Mids");
      default:
        return tr("Agudos", "Highs");
    }
  }

  const TONE_MAX = 6;
  const FREQS = logFreqs(240);
  const PAD = { left: 34, right: 12, top: 12, bottom: 24 };

  const mic = $derived(mixer.data?.mic);

  // --- Texto -----------------------------------------------------------------

  const num = (v: number, digits: number): string =>
    v.toLocaleString(locale(), { maximumFractionDigits: digits, minimumFractionDigits: 0 });

  function hzText(hz: number): string {
    return hz < 1000 ? `${Math.round(hz)} Hz` : `${num(hz / 1000, hz < 10_000 ? 1 : 0)} kHz`;
  }

  function dbText(db: number): string {
    const sign = db > 0 ? "+" : db < 0 ? "−" : "";
    return `${sign}${num(Math.abs(db), 1)} dB`;
  }

  function shapeText(shape: BandShape): string {
    return SHAPES.find((s) => s.shape === shape)?.text ?? shape;
  }

  /** Nombre de la banda según su tipo y frecuencia: con palabras de voz en
   * Mejorar voz y de música en Mejorar sonido. */
  function bandName(b: VozBand): string {
    return sound ? musicBandName(b) : voiceBandName(b);
  }

  function musicBandName(b: VozBand): string {
    switch (b.shape) {
      case "lowCut":
        return tr("Corte de graves", "Low cut");
      case "highCut":
        return tr("Corte de agudos", "High cut");
      case "lowShelf":
        return b.hz < 60 ? tr("Subgraves", "Sub-bass") : tr("Graves", "Bass");
      case "highShelf":
        return b.hz >= 8000 ? tr("Brillo", "Sparkle") : tr("Agudos", "Treble");
      case "peak":
        if (b.hz < 60) return tr("Subgraves", "Sub-bass");
        if (b.hz < 250) return tr("Graves", "Bass");
        if (b.hz < 500) return tr("Cuerpo", "Body");
        if (b.hz < 2000) return tr("Medios", "Mids");
        if (b.hz < 4000) return tr("Definición", "Definition");
        if (b.hz < 6000) return tr("Presencia", "Presence");
        if (b.hz < 12000) return tr("Brillo", "Sparkle");
        return tr("Aire", "Air");
    }
  }

  function voiceBandName(b: VozBand): string {
    switch (b.shape) {
      case "lowCut":
        return tr("Corte de graves", "Low cut");
      case "highCut":
        return tr("Corte de agudos", "High cut");
      case "lowShelf":
        return tr("Graves", "Lows");
      case "highShelf":
        return b.hz >= 8000 ? tr("Aire", "Air") : tr("Agudos", "Highs");
      case "peak":
        if (b.hz < 250) return tr("Graves", "Lows");
        if (b.hz < 600) return tr("Encierro", "Boxiness");
        if (b.hz < 2000) return tr("Medios", "Mids");
        if (b.hz < 5000) return tr("Presencia", "Presence");
        if (b.hz < 9000) return tr("Sibilancia", "Sibilance");
        return tr("Aire", "Air");
    }
  }

  // --- Cambios y deshacer ----------------------------------------------------

  let history = $state<VozBand[][]>([]);
  let lastEdit = 0;

  const copy = (list: VozBand[]): VozBand[] => list.map((b) => ({ ...b }));

  /** Cambia las bandas. Los cambios seguidos (un arrastre) son un solo paso
   * de "Deshacer". */
  function edit(next: VozBand[]): void {
    const now = performance.now();
    if (now - lastEdit > 600) history = [...history.slice(-49), copy(bands)];
    lastEdit = now;
    onchange({ bands: next, ...(on ? {} : { eq: true }) });
  }

  function editBand(i: number, patch: Partial<VozBand>): void {
    const next = copy(bands);
    next[i] = { ...next[i], ...patch };
    edit(next);
  }

  function undo(): void {
    const prev = history.at(-1);
    if (!prev) return;
    history = history.slice(0, -1);
    lastEdit = 0;
    onchange({ bands: prev });
  }

  const clamp = (v: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, v));

  function roundHz(hz: number): number {
    const step = hz < 1000 ? 1 : hz < 10_000 ? 10 : 100;
    return clamp(Math.round(hz / step) * step, HZ.min, HZ.max);
  }

  const toTenths = (db: number): number => Math.round(clamp(db, -DB_MAX, DB_MAX) * 10);
  const toHundredths = (q: number): number => Math.round(clamp(q, Q.min, Q.max) * 100);

  // --- Gráfica ---------------------------------------------------------------

  let gw = $state(800);
  let gh = $state(320);
  const plotW = $derived(Math.max(1, gw - PAD.left - PAD.right));
  const plotH = $derived(Math.max(1, gh - PAD.top - PAD.bottom));

  const x = (hz: number): number => PAD.left + (Math.log10(hz / HZ.min) / 3) * plotW;
  const y = (db: number): number => PAD.top + ((DB_MAX - clamp(db, -DB_MAX, DB_MAX)) / (2 * DB_MAX)) * plotH;
  const hzAt = (px: number): number => HZ.min * 1000 ** clamp((px - PAD.left) / plotW, 0, 1);
  const dbAt = (py: number): number => DB_MAX - ((py - PAD.top) / plotH) * 2 * DB_MAX;

  function path(db: (hz: number) => number): string {
    return FREQS.map((f, i) => `${i ? "L" : "M"}${x(f).toFixed(1)} ${y(db(f)).toFixed(1)}`).join("");
  }

  const curve = $derived(path((f) => curveDb(bands, f)));
  const fill = $derived(`${curve}L${x(HZ.max)} ${y(0)}L${x(HZ.min)} ${y(0)}Z`);

  let selected = $state<number | null>(null);
  let hovered = $state<number | null>(null);
  let dragging = $state<number | null>(null);
  let svg: SVGSVGElement | undefined = $state();

  const shown = $derived(dragging ?? hovered ?? selected);
  const selectedCurve = $derived(
    selected !== null && bands[selected]?.on ? path((f) => bandDb(bands[selected!], f)) : "",
  );

  function pointY(b: VozBand): number {
    return y(hasGain(b.shape) && b.on ? b.db / 10 : 0);
  }

  function local(e: PointerEvent | MouseEvent | WheelEvent): { px: number; py: number } {
    const r = svg!.getBoundingClientRect();
    return { px: e.clientX - r.left, py: e.clientY - r.top };
  }

  function startDrag(e: PointerEvent, i: number): void {
    if (e.button !== 0 || !svg) return;
    e.preventDefault();
    e.stopPropagation();
    svg.setPointerCapture(e.pointerId);
    selected = i;
    dragging = i;
    (e.currentTarget as SVGGElement).focus();
  }

  function drag(e: PointerEvent): void {
    if (dragging === null) return;
    const { px, py } = local(e);
    const b = bands[dragging];
    editBand(dragging, {
      on: true,
      hz: roundHz(hzAt(px)),
      ...(hasGain(b.shape) ? { db: toTenths(Math.round(dbAt(py) * 2) / 2) } : {}),
    });
  }

  function endDrag(): void {
    dragging = null;
  }

  function wheel(e: WheelEvent): void {
    const i = hovered ?? selected;
    if (i === null) return;
    e.preventDefault();
    const q = bands[i].q / 100;
    editBand(i, { q: toHundredths(e.deltaY < 0 ? q * 1.1 : q / 1.1) });
  }

  /** Doble clic en un hueco: enciende una banda apagada ahí mismo. */
  function addPoint(e: MouseEvent): void {
    const free = bands.findIndex((b) => !b.on);
    if (free < 0) return;
    const { px, py } = local(e);
    editBand(free, { on: true, shape: "peak", hz: roundHz(hzAt(px)), db: toTenths(Math.round(dbAt(py) * 2) / 2), q: 100 });
    selected = free;
  }

  function keyPoint(e: KeyboardEvent, i: number): void {
    const b = bands[i];
    const big = e.shiftKey;
    switch (e.key) {
      case "ArrowLeft":
      case "ArrowRight": {
        const steps = (e.key === "ArrowRight" ? 1 : -1) * (big ? 4 : 1);
        editBand(i, { hz: roundHz(b.hz * 2 ** (steps / 12)) });
        break;
      }
      case "ArrowUp":
      case "ArrowDown":
        if (!hasGain(b.shape)) return;
        editBand(i, { db: toTenths(b.db / 10 + (e.key === "ArrowUp" ? 1 : -1) * (big ? 1 : 0.5)) });
        break;
      case "PageUp":
      case "PageDown":
        editBand(i, { q: toHundredths((b.q / 100) * (e.key === "PageUp" ? 1.1 : 1 / 1.1)) });
        break;
      case "Enter":
      case " ":
        editBand(i, { on: !b.on });
        break;
      default:
        return;
    }
    e.preventDefault();
  }

  // --- Tono rápido -----------------------------------------------------------

  function zoneBands(zone: (typeof ZONES)[number]): number[] {
    return bands.flatMap((b, i) => (hasGain(b.shape) && b.hz >= zone.from && b.hz < zone.to ? [i] : []));
  }

  function toneOf(zone: (typeof ZONES)[number]): number {
    const idx = zoneBands(zone);
    if (!idx.length) return 0;
    const mean = idx.reduce((s, i) => s + (bands[i].on ? bands[i].db / 10 : 0), 0) / idx.length;
    return clamp(Math.round(mean * 2) / 2, -TONE_MAX, TONE_MAX);
  }

  function setTone(zone: (typeof ZONES)[number], value: number): void {
    const delta = value - toneOf(zone);
    if (!delta) return;
    const next = copy(bands);
    for (const i of zoneBands(zone)) {
      const b = next[i];
      next[i] = { ...b, on: true, db: toTenths((b.on ? b.db / 10 : 0) + delta) };
    }
    edit(next);
  }

  const activePreset = $derived(builtIn.find((p) => sameBands(p.bands, bands))?.name ?? null);
  const activeOwn = $derived(presets.find((p) => sameBands(p.bands, bands))?.name ?? null);

  // --- Tu voz ahora --------------------------------------------------------------

  /** Escala del espectro: de −90 dBFS (abajo) a −20 (arriba). */
  const SPEC = { min: -90, max: -20 };
  const voice = $derived.by(() => {
    if (!spectrum?.length) return "";
    const n = spectrum.length;
    const yOf = (db: number) =>
      PAD.top + (1 - clamp((db - SPEC.min) / (SPEC.max - SPEC.min), 0, 1)) * plotH;
    const pts = spectrum.map((db, i) => `${x(20 * 1000 ** ((i + 0.5) / n)).toFixed(1)} ${yOf(db).toFixed(1)}`);
    const bottom = PAD.top + plotH;
    return `M${x(HZ.min)} ${bottom}L${pts.join("L")}L${x(HZ.max)} ${bottom}Z`;
  });

  // --- Comparar (mantener pulsado: el ecualizador se apaga) -----------------------

  let comparing = $state(false);

  function compareStart(): void {
    if (comparing || !on) return;
    comparing = true;
    onchange({ eq: false });
  }

  function compareEnd(): void {
    if (!comparing) return;
    comparing = false;
    onchange({ eq: true });
  }

  $effect(() => () => {
    if (comparing) onchange({ eq: true });
  });

  // --- Preajustes propios -----------------------------------------------------------

  let saving = $state(false);
  let saveName = $state("");

  function openSave(): void {
    saveName = activeOwn ?? "";
    saving = true;
  }

  async function savePreset(): Promise<void> {
    const name = saveName.trim();
    if (!name) return;
    try {
      if (sound) await mixer.saveSoundPreset(name, copy(bands));
      else await mixer.saveVozPreset(name, copy(bands));
      saving = false;
    } catch (e) {
      mixer.showError(e);
    }
  }

  async function deletePreset(name: string): Promise<void> {
    try {
      if (sound) await mixer.deleteSoundPreset(name);
      else await mixer.deleteVozPreset(name);
    } catch (e) {
      mixer.showError(e);
    }
  }

  /** Número escrito en una tarjeta (acepta coma decimal). Si no es un
   * número, vuelve a mostrar el valor de antes (`now`). */
  function numberInput(e: Event, now: string, apply: (v: number) => void): void {
    const input = e.currentTarget as HTMLInputElement;
    const v = Number(input.value.trim().replace(",", "."));
    if (input.value.trim() !== "" && Number.isFinite(v)) apply(v);
    else input.value = now;
  }
</script>

<header>
  <button type="button" class="back" onclick={onback}>
    <Icon name="chevron" size={14} />
    {sound ? tr("Mejorar sonido", "Enhance sound") : tr("Mejorar voz", "Enhance voice")}
  </button>
  <h2 id="voz-panel-title">{tr("Ecualizador", "Equalizer")}</h2>
  <input
    type="checkbox"
    role="switch"
    checked={on}
    aria-label={tr("Ecualizador", "Equalizer")}
    onchange={(e) => onchange({ eq: e.currentTarget.checked })}
  />
  <span class="spacer"></span>
  <button type="button" class="tool" disabled={!history.length} onclick={undo}>{tr("Deshacer", "Undo")}</button>
  <button type="button" class="tool" onclick={() => edit(copy(FLAT))}>{tr("Plano", "Flat")}</button>
  <button
    type="button"
    class="tool"
    class:on={comparing}
    disabled={!on && !comparing}
    title={sound
      ? tr("Mantén pulsado para oír el sonido sin el ecualizador", "Hold to hear the sound without the equalizer")
      : tr("Mantén pulsado para oír tu voz sin el ecualizador", "Hold to hear your voice without the equalizer")}
    onpointerdown={(e) => {
      if (e.button === 0) compareStart();
    }}
    onpointerup={compareEnd}
    onpointerleave={compareEnd}
    onpointercancel={compareEnd}
    onkeydown={(e) => {
      if ((e.key === " " || e.key === "Enter") && !e.repeat) {
        e.preventDefault();
        compareStart();
      }
    }}
    onkeyup={(e) => {
      if (e.key === " " || e.key === "Enter") compareEnd();
    }}
    onblur={compareEnd}
  >
    {comparing ? tr("Sin ecualizador…", "Without equalizer…") : tr("Mantener para comparar", "Hold to compare")}
  </button>
  {#if !sound}
  <button
    type="button"
    class="tool"
    class:on={mic?.listen}
    disabled={!mic?.policyAvailable}
    aria-pressed={mic?.listen ?? false}
    title={tr("Escucharte por la salida de audio, con la mejora aplicada", "Hear yourself through the audio output, with the enhancement applied")}
    onclick={() => mixer.toggleMicListen()}
  >
    <Icon name="headphones" size={15} />
    {tr("Escucharme", "Hear myself")}
  </button>
  {/if}
  {#if saving}
    <form
      class="save"
      onsubmit={(e) => {
        e.preventDefault();
        void savePreset();
      }}
    >
      <!-- svelte-ignore a11y_autofocus -->
      <input
        type="text"
        maxlength="24"
        placeholder={tr("Nombre del preajuste", "Preset name")}
        aria-label={tr("Nombre del preajuste", "Preset name")}
        autofocus
        bind:value={saveName}
        onkeydown={(e) => {
          if (e.key === "Escape") {
            e.preventDefault();
            e.stopPropagation();
            saving = false;
          }
        }}
      />
      <button type="submit" class="tool" disabled={!saveName.trim()}>{tr("Guardar", "Save")}</button>
      <button type="button" class="tool" onclick={() => (saving = false)}>{tr("Cancelar", "Cancel")}</button>
    </form>
  {:else}
    <button type="button" class="tool" onclick={openSave}>{tr("Guardar preajuste…", "Save preset…")}</button>
  {/if}
</header>

<div class="presets" role="group" aria-label={tr("Preajustes", "Presets")}>
  <span class="label">{tr("Preajustes", "Presets")}</span>
  {#each builtIn as p (p.name)}
    <button
      type="button"
      class="chip"
      aria-pressed={activePreset === p.name}
      title={p.hint}
      onclick={() => edit(copy(p.bands))}
    >
      {p.name}
    </button>
  {/each}
  {#each presets as p (p.name)}
    <span class="own" class:active={activeOwn === p.name}>
      <button type="button" class="chip" aria-pressed={activeOwn === p.name} onclick={() => edit(copy(p.bands))}>
        ★ {p.name}
      </button>
      <button
        type="button"
        class="remove"
        aria-label={tr(`Borrar el preajuste ${p.name}`, `Delete the ${p.name} preset`)}
        title={tr("Borrar", "Delete")}
        onclick={() => deletePreset(p.name)}
      >
        <Icon name="close" size={11} />
      </button>
    </span>
  {/each}
</div>

<div class="main" class:dim={!on}>
  <div class="graph" bind:clientWidth={gw} bind:clientHeight={gh}>
    <svg
      bind:this={svg}
      width={gw}
      height={gh}
      role="application"
      aria-label={tr("Curva del ecualizador", "Equalizer curve")}
      onpointermove={drag}
      onpointerup={endDrag}
      onpointercancel={endDrag}
      ondblclick={addPoint}
      onwheel={wheel}
    >
      {#each ZONES as z (z.name)}
        <text class="zone" x={(x(z.from) + x(z.to)) / 2} y={PAD.top + plotH - 8}>{zoneName(z)}</text>
      {/each}
      {#each GRID_HZ as f (f)}
        <line class="grid" x1={x(f)} x2={x(f)} y1={PAD.top} y2={PAD.top + plotH} />
        <text class="axis" x={x(f)} y={gh - 6} text-anchor="middle">{f < 1000 ? f : `${f / 1000}k`}</text>
      {/each}
      {#each GRID_DB as d (d)}
        <line class="grid" class:zero={d === 0} x1={PAD.left} x2={PAD.left + plotW} y1={y(d)} y2={y(d)} />
        <text class="axis" x={PAD.left - 6} y={y(d) + 4} text-anchor="end">{d > 0 ? `+${d}` : d}</text>
      {/each}

      {#if voice}
        <path class="voice" d={voice} />
      {/if}
      <path class="fill" d={fill} />
      {#if selectedCurve}
        <path class="band-curve" d={selectedCurve} style:stroke={COLORS[selected!]} />
      {/if}
      <path class="curve" d={curve} />

      {#each bands as b, i (i)}
        <g
          class="point"
          class:off={!b.on}
          class:selected={selected === i}
          transform="translate({x(b.hz)} {pointY(b)})"
          style:--c={COLORS[i]}
          role="slider"
          tabindex="0"
          aria-label={tr(`Banda ${i + 1}: ${bandName(b)}`, `Band ${i + 1}: ${bandName(b)}`)}
          aria-valuemin={HZ.min}
          aria-valuemax={HZ.max}
          aria-valuenow={b.hz}
          aria-valuetext="{shapeText(b.shape)}, {hzText(b.hz)}{hasGain(b.shape)
            ? `, ${dbText(b.db / 10)}`
            : ''}, Q {num(b.q / 100, 2)}{b.on ? '' : ', apagada'}"
          onpointerdown={(e) => startDrag(e, i)}
          onpointerenter={() => (hovered = i)}
          onpointerleave={() => (hovered = null)}
          onfocus={() => (selected = i)}
          onkeydown={(e) => keyPoint(e, i)}
          ondblclick={(e) => {
            e.stopPropagation();
            if (hasGain(b.shape)) editBand(i, { db: 0 });
          }}
        >
          {#if selected === i}<circle class="ring" r="15" />{/if}
          <circle r="10" />
          <text y="4" text-anchor="middle">{i + 1}</text>
        </g>
      {/each}
    </svg>

    <div class="legend" aria-hidden="true">
      <span class="key curve-key"></span>{tr("Curva", "Curve")}
      {#if voice}<span class="key voice-key"></span>{sound ? tr("Lo que suena ahora", "What's playing now") : tr("Tu voz ahora", "Your voice now")}{/if}
    </div>

    {#if shown !== null}
      {@const b = bands[shown]}
      <div
        class="tip"
        style:left="{clamp(x(b.hz), 90, gw - 90)}px"
        style:top="{pointY(b)}px"
        class:below={pointY(b) < 70}
      >
        <b>{bandName(b)}</b> · {shapeText(b.shape)}<br />
        {hzText(b.hz)}{#if hasGain(b.shape)} · <b>{dbText(b.db / 10)}</b>{/if} · Q {num(b.q / 100, 2)}
      </div>
    {/if}
  </div>

  <aside class="tone">
    <h3>{tr("Tono rápido", "Quick tone")}</h3>
    <div class="sliders">
      {#each ZONES as z (z.name)}
        {@const v = toneOf(z)}
        <label>
          <span>{zoneName(z)}</span>
          <input
            type="range"
            min={-TONE_MAX}
            max={TONE_MAX}
            step="0.5"
            value={v}
            disabled={!zoneBands(z).length}
            aria-valuetext={dbText(v)}
            oninput={(e) => setTone(z, Number(e.currentTarget.value))}
          />
          <span class="v">{v > 0 ? "+" : v < 0 ? "−" : ""}{num(Math.abs(v), 1)}</span>
        </label>
      {/each}
    </div>
    <p>{tr("Mueven varias bandas a la vez.", "They move several bands at once.")}</p>
  </aside>
</div>

<div class="bands">
  {#each bands as b, i (i)}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div
      class="band"
      class:off={!b.on}
      class:selected={selected === i}
      style:--c={COLORS[i]}
      onclick={() => (selected = i)}
    >
      <div class="band-head">
        <span class="n">{i + 1}</span>
        <span class="band-name">{bandName(b)}</span>
        <input
          type="checkbox"
          role="switch"
          checked={b.on}
          aria-label={tr(`Banda ${i + 1}`, `Band ${i + 1}`)}
          onchange={(e) => editBand(i, { on: e.currentTarget.checked })}
        />
      </div>
      <select
        aria-label={tr(`Tipo de la banda ${i + 1}`, `Band ${i + 1} type`)}
        value={b.shape}
        onchange={(e) => editBand(i, { shape: e.currentTarget.value as BandShape })}
      >
        {#each SHAPES as s (s.shape)}
          <option value={s.shape}>{s.text}</option>
        {/each}
      </select>
      <label>
        {tr("Frecuencia", "Frequency")}
        <span class="field">
          <input
            type="text"
            inputmode="numeric"
            value={b.hz}
            aria-label={tr(`Frecuencia de la banda ${i + 1} en Hz`, `Band ${i + 1} frequency in Hz`)}
            onchange={(e) => numberInput(e, String(b.hz), (v) => editBand(i, { hz: roundHz(v) }))}
          />Hz
        </span>
      </label>
      <label>
        {tr("Ganancia", "Gain")}
        {#if hasGain(b.shape)}
          <span class="field">
            <input
              type="text"
              inputmode="decimal"
              value={num(b.db / 10, 1)}
              aria-label={tr(`Ganancia de la banda ${i + 1} en dB`, `Band ${i + 1} gain in dB`)}
              onchange={(e) => numberInput(e, num(b.db / 10, 1), (v) => editBand(i, { db: toTenths(v) }))}
            />dB
          </span>
        {:else}
          <span class="field none">—</span>
        {/if}
      </label>
      <label>
        {tr("Ancho (Q)", "Width (Q)")}
        <span class="field">
          <input
            type="text"
            inputmode="decimal"
            value={num(b.q / 100, 2)}
            aria-label={tr(`Ancho (Q) de la banda ${i + 1}`, `Band ${i + 1} width (Q)`)}
            onchange={(e) => numberInput(e, num(b.q / 100, 2), (v) => editBand(i, { q: toHundredths(v) }))}
          />
        </span>
      </label>
    </div>
  {/each}
</div>

<footer>
  {tr(
    "Frecuencias de 20 Hz a 20 kHz · ±15 dB · Arrastra un punto · rueda = ancho (Q) · doble clic en un hueco = encender una banda apagada ahí · doble clic en un punto = volverlo a 0 dB",
    "Frequencies from 20 Hz to 20 kHz · ±15 dB · Drag a point · wheel = width (Q) · double-click an empty spot = turn on a band that's off there · double-click a point = back to 0 dB",
  )}
</footer>

<style>
  header {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: 12px 18px;
    border-bottom: 1px solid var(--border);
  }

  h2 {
    margin: 0;
    font-size: 17px;
  }

  .spacer {
    flex: 1;
  }

  .back {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 4px 6px 4px 0;
    border: none;
    background: none;
    color: var(--text-secondary);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }

  .back :global(svg) {
    transform: rotate(90deg);
  }

  .back:hover {
    color: var(--text);
  }

  .tool {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--overlay-1);
    color: var(--text);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }

  .tool:hover:not(:disabled) {
    border-color: var(--border-hover);
  }

  .tool:disabled {
    cursor: default;
    opacity: 0.5;
  }

  .tool.on {
    border-color: color-mix(in srgb, var(--meter) 50%, transparent);
    background: color-mix(in srgb, var(--meter) 15%, transparent);
    color: color-mix(in srgb, var(--meter) var(--accent-text-mix), #000);
  }

  .presets {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding: 10px 18px;
    border-bottom: 1px solid var(--border);
  }

  .label {
    margin-right: 4px;
    color: var(--text-secondary);
    font-size: 12px;
  }

  .chip {
    height: 28px;
    padding: 0 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    background: var(--overlay-1);
    color: var(--text);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }

  .chip:hover {
    border-color: var(--border-hover);
  }

  .chip[aria-pressed="true"] {
    border-color: color-mix(in srgb, var(--meter) 60%, transparent);
    background: color-mix(in srgb, var(--meter) 18%, transparent);
    color: color-mix(in srgb, var(--meter) var(--accent-text-mix), #000);
    font-weight: 600;
  }

  .main {
    flex: 1;
    display: flex;
    gap: 12px;
    min-height: 220px;
    padding: 12px 18px;
    transition: opacity 120ms ease;
  }

  .main.dim {
    opacity: 0.55;
  }

  .graph {
    position: relative;
    flex: 1;
    min-width: 0;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg-window);
    overflow: hidden;
  }

  svg {
    position: absolute;
    inset: 0;
    display: block;
    touch-action: none;
    user-select: none;
  }

  .grid {
    stroke: var(--overlay-2);
    stroke-width: 1;
  }

  .grid.zero {
    stroke: var(--overlay-4);
  }

  .axis {
    fill: var(--text-faint);
    font-size: 10px;
  }

  .zone {
    fill: var(--text-faint);
    font-size: 11px;
    text-anchor: middle;
    opacity: 0.7;
  }

  .voice {
    fill: color-mix(in srgb, #818cf8 22%, transparent);
    stroke: color-mix(in srgb, #818cf8 70%, transparent);
    stroke-width: 1;
  }

  .legend {
    position: absolute;
    top: 8px;
    right: 12px;
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--text-secondary);
    font-size: 11px;
    pointer-events: none;
  }

  .key {
    width: 14px;
    height: 3px;
    margin-left: 6px;
    border-radius: 2px;
  }

  .curve-key {
    background: var(--meter);
  }

  .voice-key {
    background: #818cf8;
  }

  .own {
    position: relative;
    display: inline-flex;
  }

  .own .chip {
    padding-right: 24px;
  }

  .own .remove {
    position: absolute;
    top: 50%;
    right: 5px;
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    padding: 0;
    border: none;
    border-radius: 50%;
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
    transform: translateY(-50%);
  }

  .own .remove:hover {
    background: var(--overlay-3);
    color: var(--text);
  }

  .save {
    display: flex;
    gap: 6px;
  }

  .save input {
    width: 170px;
    height: 30px;
    padding: 0 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--overlay-1);
    color: var(--text);
    font: inherit;
    font-size: 12px;
  }

  .fill {
    fill: color-mix(in srgb, var(--meter) 12%, transparent);
  }

  .curve {
    fill: none;
    stroke: var(--meter);
    stroke-width: 2.5;
    stroke-linejoin: round;
  }

  .band-curve {
    fill: none;
    stroke-width: 1.5;
    stroke-dasharray: 4 3;
    opacity: 0.8;
  }

  .point {
    cursor: grab;
    outline: none;
  }

  .point circle {
    fill: var(--c);
    stroke: var(--bg-window);
    stroke-width: 2;
  }

  .point .ring {
    fill: color-mix(in srgb, var(--c) 20%, transparent);
    stroke: var(--c);
    stroke-width: 1.5;
  }

  .point text {
    fill: #111;
    font-size: 11px;
    font-weight: 700;
    pointer-events: none;
  }

  .point.off circle:not(.ring) {
    fill: var(--muted-fill);
  }

  .point.off text {
    fill: var(--text-secondary);
  }

  .point:focus-visible .ring,
  .point:focus-visible circle:not(.ring) {
    stroke: var(--text-strong);
  }

  .tip {
    position: absolute;
    z-index: 1;
    padding: 6px 10px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--tooltip-bg);
    font-size: 12px;
    line-height: 1.4;
    white-space: nowrap;
    pointer-events: none;
    transform: translate(-50%, calc(-100% - 20px));
  }

  .tip.below {
    transform: translate(-50%, 20px);
  }

  .tone {
    display: flex;
    flex-direction: column;
    width: 160px;
    flex-shrink: 0;
    padding: 12px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg-window);
    overflow: hidden;
  }

  h3 {
    margin: 0 0 10px;
    font-size: 13px;
  }

  .sliders {
    flex: 1;
    display: flex;
    justify-content: space-between;
    min-height: 0;
  }

  .sliders label {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    color: var(--text-secondary);
    font-size: 11px;
  }

  .sliders input {
    flex: 1;
    width: 22px;
    min-height: 40px;
    margin: 0;
    writing-mode: vertical-lr;
    direction: rtl;
    accent-color: var(--meter);
    cursor: pointer;
  }

  .sliders .v {
    color: var(--text);
    font-variant-numeric: tabular-nums;
  }

  .tone p {
    margin: 10px 0 0;
    color: var(--text-faint);
    font-size: 11px;
    line-height: 1.35;
  }

  .bands {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(128px, 1fr));
    gap: 8px;
    padding: 0 18px 12px;
  }

  .band {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg-window);
    font-size: 11px;
  }

  .band.selected {
    border-color: var(--c);
    box-shadow: 0 0 0 1px var(--c);
  }

  .band.off > :not(.band-head),
  .band.off .band-name {
    opacity: 0.45;
  }

  .band-head {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .n {
    display: grid;
    flex-shrink: 0;
    place-items: center;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: var(--c);
    color: #111;
    font-size: 10px;
    font-weight: 700;
  }

  .band-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    font-size: 12px;
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  select {
    height: 24px;
    padding: 0 4px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--overlay-1);
    color: var(--text);
    font: inherit;
    font-size: 11px;
  }

  select option {
    background: var(--bg-column);
  }

  .band label {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 4px;
    color: var(--text-secondary);
  }

  .field {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    color: var(--text-secondary);
  }

  .field input {
    width: 48px;
    height: 20px;
    padding: 0 4px;
    border: 1px solid transparent;
    border-radius: 4px;
    background: transparent;
    color: var(--text);
    font: inherit;
    font-weight: 600;
    text-align: right;
    font-variant-numeric: tabular-nums;
  }

  .field input:hover,
  .field input:focus {
    border-color: var(--border);
    background: var(--overlay-1);
    outline: none;
  }

  .field.none {
    padding-right: 4px;
  }

  footer {
    padding: 10px 18px;
    border-top: 1px solid var(--border);
    color: var(--text-secondary);
    font-size: 11px;
  }

  /* Interruptores (como en el panel). */
  input[role="switch"] {
    appearance: none;
    position: relative;
    flex-shrink: 0;
    width: 34px;
    height: 20px;
    margin: 0;
    border-radius: 10px;
    background: var(--muted-fill);
    cursor: pointer;
    transition: background 120ms ease;
  }

  .band input[role="switch"] {
    width: 28px;
    height: 16px;
  }

  input[role="switch"]::after {
    content: "";
    position: absolute;
    top: 3px;
    left: 3px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--thumb-top);
    box-shadow: 0 1px 2px var(--shadow-soft);
    transition: transform 120ms ease;
  }

  .band input[role="switch"]::after {
    top: 2px;
    left: 2px;
    width: 12px;
    height: 12px;
  }

  input[role="switch"]:checked {
    background: var(--meter);
  }

  input[role="switch"]:checked::after {
    transform: translateX(14px);
  }

  .band input[role="switch"]:checked::after {
    transform: translateX(12px);
  }

  button:focus-visible,
  select:focus-visible,
  input:focus-visible {
    outline: 2px solid var(--meter);
    outline-offset: 2px;
  }
</style>
