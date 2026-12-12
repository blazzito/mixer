<script lang="ts">
  // Panel de "Mejorar voz" (la tuerca de la tarjeta del micrófono): cada
  // bloque de la cadena con su interruptor y sus ajustes, en el orden en que
  // suenan. Modo Simple: lo esencial. Avanzado: detalles de cada bloque y el
  // orden de la puerta, el ecualizador, el de-esser y "Nivelar voz".
  //
  // Los cambios se mandan a Rust mientras se mueven (como mucho cada 80 ms);
  // Rust los valida y el efecto los toma en vivo.
  //
  // Mientras está abierto pide los medidores (~20 veces por segundo): el
  // efecto solo mide mientras alguien los pide, y al cerrar se le avisa.
  import { untrack } from "svelte";
  import { flip } from "svelte/animate";
  import { api, type VozBlock, type VozMeters, type VozSettings } from "./api";
  import { curveDb, logFreqs } from "./eqmath";
  import { presetName } from "./eqpresets";
  import { locale, tr } from "./i18n.svelte";
  import CopySettings from "./CopySettings.svelte";
  import Icon from "./Icon.svelte";
  import { mixer } from "./mixer.svelte";
  import { motionMs } from "./motion";
  import VozEq from "./VozEq.svelte";
  import VozRange from "./VozRange.svelte";

  let { micName }: { micName: string } = $props();

  const SAVE_MS = 80;
  const METERS_MS = 50;
  /** Cuánto escucha "Detectar mi ruido". */
  const DETECT_MS = 3000;
  const CUTOFFS = [60, 80, 100, 120];
  const RECOMMENDED: VozBlock[] = ["gate", "eq", "deEsser", "level"];
  /** Nombre y explicación de cada bloque que se puede reordenar. */
  function blockText(block: VozBlock): { name: string; detail: string } {
    switch (block) {
      case "gate":
        return { name: tr("Puerta de ruido", "Noise gate"), detail: tr("Silencia cuando no hablas", "Silences when you don't talk") };
      case "eq":
        return { name: tr("Ecualizador", "Equalizer"), detail: tr("8 bandas", "8 bands") };
      case "deEsser":
        return { name: "De-esser", detail: tr('Suaviza las "s"', 'Softens harsh "s"') };
      case "level":
        return { name: tr("Nivelar voz", "Level voice"), detail: tr("Compresor", "Compressor") };
    }
  }

  let dialog: HTMLDialogElement | undefined = $state();
  let settings = $state<VozSettings | null>(null);
  let loadError = $state<string | null>(null);
  const advanced = $derived(mixer.vozAdvanced);
  let open = $state<Record<string, boolean>>({});
  let confirmRemove = $state(false);
  /** Editor grande del ecualizador abierto (en lugar de la lista). */
  let eqOpen = $state(false);
  /** Último nivel de ruido distinto de 0 (para volver a encenderlo). */
  let lastNoise = 80;

  const mic = $derived(mixer.data?.mic);
  /** El micrófono con el que se abrió el panel. */
  const micId = untrack(() => mic?.defaultDeviceId ?? null);

  $effect(() => {
    if (!dialog || dialog.open) return;
    dialog.showModal();
  });

  // Cargar al abrir.
  api
    .getVozSettings()
    .then((s) => {
      settings = s;
      if (s.noise > 0) lastNoise = s.noise;
    })
    .catch((e: unknown) => (loadError = String(e)));

  // Si cambia el micrófono o se quita el efecto, el panel ya no vale.
  $effect(() => {
    const state = mic?.voz?.state;
    if (mic?.defaultDeviceId !== micId || state === "notInstalled" || state === "unavailable") {
      close();
    }
  });

  function close(): void {
    compareEnd();
    flush();
    dialog?.close();
    mixer.vozPanelOpen = false;
  }

  function setMode(next: boolean): void {
    mixer.vozAdvanced = next;
  }

  // --- Medidores -------------------------------------------------------------

  let meters = $state<VozMeters | null>(null);
  let watching = true;

  const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

  async function pollMeters(): Promise<void> {
    while (watching) {
      try {
        const m = await api.getVozMeters();
        if (watching) meters = m;
      } catch {
        meters = null;
        await sleep(1000);
      }
      await sleep(METERS_MS);
    }
  }
  void pollMeters();

  $effect(() => () => {
    watching = false;
    api.stopVozMeters().catch(() => {});
  });

  /** Ancho (0-100 %) de un nivel en dBFS, de −60 a 0. */
  const levelPct = (db: number): number => Math.max(0, Math.min(100, ((db + 60) / 60) * 100));

  // --- Comparar (mantener pulsado) -------------------------------------------

  let comparing = $state(false);

  function compareStart(): void {
    if (comparing || !settings?.enabled) return;
    comparing = true;
    update({ enabled: false });
  }

  function compareEnd(): void {
    if (!comparing) return;
    comparing = false;
    update({ enabled: true });
  }

  // --- Detectar mi ruido ------------------------------------------------------

  type Detect = { phase: "listening"; left: number } | { phase: "done"; noise: number; threshold: number };
  let detect = $state<Detect | null>(null);

  /** Escucha 3 s de silencio y pone el umbral de la puerta 10 dB por encima
   * del ruido (lo que le llega a la puerta, en su sitio de la cadena). */
  async function detectNoise(): Promise<void> {
    if (detect?.phase === "listening") return;
    const samples: number[] = [];
    const start = performance.now();
    detect = { phase: "listening", left: 3 };
    while (performance.now() - start < DETECT_MS) {
      if (meters) samples.push(meters.gateInDb);
      detect = { phase: "listening", left: Math.ceil((DETECT_MS - (performance.now() - start)) / 1000) };
      await sleep(100);
    }
    if (samples.length < 10) {
      detect = null;
      mixer.showError(
        tr(
          "No llegó audio del micrófono. Prueba con alguna app usándolo.",
          "No audio came from the microphone. Try with an app using it.",
        ),
      );
      return;
    }
    samples.sort((a, b) => a - b);
    const noise = samples[Math.floor(samples.length * 0.9)];
    const threshold = Math.max(-80, Math.min(-20, Math.round(noise + 10)));
    update({ gate: true, gateDb: -threshold });
    detect = { phase: "done", noise: Math.round(noise), threshold };
  }

  // --- Guardar (con freno: al arrastrar llegan muchos cambios) -------------

  let timer: ReturnType<typeof setTimeout> | undefined;
  let pending = false;

  function send(): void {
    if (!settings) return;
    api.setVozSettings($state.snapshot(settings)).catch((e: unknown) => mixer.showError(e));
  }

  function schedule(): void {
    if (timer) {
      pending = true;
      return;
    }
    send();
    timer = setTimeout(() => {
      timer = undefined;
      if (pending) {
        pending = false;
        send();
      }
    }, SAVE_MS);
  }

  function flush(): void {
    if (timer && pending) send();
    clearTimeout(timer);
    timer = undefined;
    pending = false;
  }

  function update(patch: Partial<VozSettings>): void {
    if (!settings) return;
    Object.assign(settings, patch);
    schedule();
  }

  // --- Orden (modo avanzado) ------------------------------------------------

  let list: HTMLElement | undefined = $state();
  let dragging = $state<VozBlock | null>(null);

  function move(block: VozBlock, to: number): void {
    if (!settings) return;
    const order = settings.order.filter((b) => b !== block);
    order.splice(Math.max(0, Math.min(order.length, to)), 0, block);
    if (order.join() !== settings.order.join()) update({ order });
  }

  function startDrag(e: PointerEvent, block: VozBlock): void {
    if (e.button !== 0) return;
    e.preventDefault();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    dragging = block;
  }

  function dragMove(e: PointerEvent): void {
    if (!dragging || !list || !settings) return;
    const cards = [...list.querySelectorAll<HTMLElement>("[data-block]")];
    const others = cards.filter((c) => c.dataset.block !== dragging);
    const index = others.filter((c) => {
      const r = c.getBoundingClientRect();
      return e.clientY > r.top + r.height / 2;
    }).length;
    move(dragging, index);
  }

  function endDrag(): void {
    dragging = null;
  }

  function keyMove(e: KeyboardEvent, block: VozBlock): void {
    if (!settings) return;
    const at = settings.order.indexOf(block);
    if (e.key === "ArrowUp") move(block, at - 1);
    else if (e.key === "ArrowDown") move(block, at + 1);
    else return;
    e.preventDefault();
  }

  // --- Textos ---------------------------------------------------------------

  function levelText(amount: number): string {
    return amount < 34 ? tr("Suave", "Gentle") : amount < 67 ? tr("Media", "Medium") : tr("Fuerte", "Strong");
  }

  function dbText(db: number): string {
    const sign = db > 0 ? "+" : db < 0 ? "−" : "";
    return `${sign}${Math.abs(db).toLocaleString(locale(), { maximumFractionDigits: 1 })} dB`;
  }

  // Curva pequeña del ecualizador (120 × 36).
  const FREQS = logFreqs(60);
  const curve = $derived.by(() => {
    if (!settings) return "";
    const bands = settings.bands;
    return FREQS.map((f, i) => {
      const x = (i / (FREQS.length - 1)) * 120;
      const db = Math.max(-15, Math.min(15, curveDb(bands, f)));
      const y = 18 - (db / 15) * 16;
      return `${i === 0 ? "M" : "L"}${x.toFixed(1)} ${y.toFixed(1)}`;
    }).join("");
  });

  async function remove(): Promise<void> {
    confirmRemove = false;
    flush();
    // Si se quita, el efecto de arriba cierra el panel.
    await mixer.removeVoz();
  }
</script>

{#snippet toggle(on: boolean, label: string, onchange: (on: boolean) => void)}
  <input
    type="checkbox"
    role="switch"
    checked={on}
    aria-label={label}
    onchange={(e) => onchange(e.currentTarget.checked)}
  />
{/snippet}

{#snippet act(db: number | undefined, on: boolean, title: string)}
  <span class="act" class:live={on && db !== undefined && db >= 1} {title}>
    {#if on && db !== undefined}
      <i style:width="{Math.min(100, (db / 24) * 100)}%"></i>
      <b>{db >= 1 ? `−${Math.round(db)} dB` : "—"}</b>
    {/if}
  </span>
{/snippet}

{#snippet chevron(id: string)}
  <button
    type="button"
    class="chevron"
    class:open={open[id]}
    aria-expanded={open[id] ?? false}
    aria-label={open[id] ? tr("Menos detalles", "Fewer details") : tr("Más detalles", "More details")}
    onclick={() => (open[id] = !open[id])}
  >
    <Icon name="chevron" size={14} />
  </button>
{/snippet}

<dialog
  bind:this={dialog}
  aria-labelledby="voz-panel-title"
  oncancel={(e) => {
    e.preventDefault();
    if (eqOpen) eqOpen = false;
    else close();
  }}
>
  <div class="panel" class:wide={eqOpen && settings}>
    {#if eqOpen && settings}
      <VozEq
        bands={settings.bands}
        on={settings.eq}
        spectrum={meters?.spectrum ?? null}
        presets={mixer.data?.vozPresets ?? []}
        onchange={(patch) => update(patch)}
        onback={() => (eqOpen = false)}
      />
    {:else}
    <header>
      <h2 id="voz-panel-title">{tr("Mejorar voz", "Enhance voice")}</h2>
      <span class="mic">{micName}</span>
      {#if settings}
        <label class="active" class:on={settings.enabled}>
          {settings.enabled ? tr("Activo", "On") : tr("Apagado", "Off")}
          {@render toggle(settings.enabled, tr("Mejorar voz", "Enhance voice"), (on) => update({ enabled: on }))}
        </label>
      {/if}
      <button type="button" class="close" aria-label={tr("Cerrar", "Close")} onclick={close}>
        <Icon name="close" size={16} />
      </button>
    </header>

    <div class="bar">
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
      <button
        type="button"
        class="tool"
        class:on={comparing}
        disabled={!settings || (!settings.enabled && !comparing)}
        title={tr("Mantén pulsado para oír tu voz sin la mejora", "Hold to hear your voice without the enhancement")}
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
        {comparing ? tr("Sin mejora…", "Without enhancement…") : tr("Mantener para comparar", "Hold to compare")}
      </button>
      <CopySettings
        kind="voice"
        deviceId={micId ?? ""}
        current={() => (settings ? $state.snapshot(settings) : null)}
        onapply={(s: VozSettings) => update(s)}
      />
      <div class="seg" role="group" aria-label={tr("Modo del panel", "Panel mode")}>
        <button type="button" aria-pressed={!advanced} onclick={() => setMode(false)}>
          {tr("Simple", "Simple")}
        </button>
        <button type="button" aria-pressed={advanced} onclick={() => setMode(true)}>
          {tr("Avanzado", "Advanced")}
        </button>
      </div>
    </div>

    <div class="levels">
      {#if meters}
        {#each [{ name: tr("Entrada", "Input"), db: meters.inputDb }, { name: tr("Salida", "Output"), db: meters.outputDb }] as l (l.name)}
          <span class="level-name">{l.name}</span>
          <span class="meter" role="meter" aria-label={tr(`Nivel de ${l.name.toLowerCase()}`, `${l.name} level`)} aria-valuemin={-60} aria-valuemax={0} aria-valuenow={Math.round(l.db)}>
            <i style:width="{levelPct(l.db)}%"></i>
          </span>
          <span class="level-db">{l.db <= -99 ? "—" : dbText(Math.round(l.db))}</span>
        {/each}
      {:else}
        <span class="hint">
          {tr(
            "Los medidores aparecen cuando alguna app (o Mixer, con la ventana a la vista) usa el micrófono.",
            "The meters show up when an app (or Mixer, with its window visible) uses the microphone.",
          )}
        </span>
      {/if}
    </div>

    {#if loadError}
      <p class="status">{tr("No se pudieron leer los ajustes:", "Couldn't read the settings:")} {loadError}</p>
    {:else if !settings}
      <p class="status">{tr("Cargando…", "Loading…")}</p>
    {:else}
      {@const s = settings}
      <div class="list" class:dim={!s.enabled} bind:this={list}>
        <!-- Filtro de graves -->
        <section class="card" class:off={!s.highPass}>
          <div class="row">
            <span class="grip"></span>
            {@render toggle(s.highPass, tr("Filtro de graves", "Low cut"), (on) => update({ highPass: on }))}
            <div class="name">{tr("Filtro de graves", "Low cut")}<small>{tr("Zumbido y golpes", "Hum and thumps")}</small></div>
            <div class="controls chips" role="group" aria-label={tr("Corte del filtro de graves", "Low cut frequency")}>
              {#each CUTOFFS.includes(s.cutoffHz) ? CUTOFFS : [...CUTOFFS, s.cutoffHz].sort((a, b) => a - b) as hz (hz)}
                <button
                  type="button"
                  class="chip"
                  aria-pressed={s.cutoffHz === hz}
                  onclick={() => update({ cutoffHz: hz })}
                >
                  {hz} Hz
                </button>
              {/each}
            </div>
          </div>
        </section>

        <!-- Supresión de ruido -->
        <section class="card" class:off={s.noise === 0}>
          <div class="row">
            <span class="grip"></span>
            {@render toggle(s.noise > 0, tr("Supresión de ruido", "Noise suppression"), (on) =>
              update({ noise: on ? lastNoise : 0 }),
            )}
            <div class="name">{tr("Supresión de ruido", "Noise suppression")}<small>{tr("IA · RNNoise", "AI · RNNoise")}</small></div>
            <div class="controls">
              <VozRange
                value={s.noise}
                min={0}
                max={100}
                label={tr("Supresión de ruido", "Noise suppression")}
                valueText="{s.noise} %"
                onchange={(v) => {
                  if (v > 0) lastNoise = v;
                  update({ noise: v });
                }}
              />
              <span class="value">{s.noise} %</span>
              {@render act(meters?.noiseRemovedDb, s.noise > 0, tr("Cuánto ruido está quitando ahora", "How much noise it is removing now"))}
            </div>
          </div>
        </section>

        <!-- Los que se pueden reordenar -->
        {#each s.order as block (block)}
          <section
            class="card"
            class:off={block === "gate"
              ? !s.gate
              : block === "eq"
                ? !s.eq
                : block === "deEsser"
                  ? !s.deess
                  : !s.level}
            class:dragging={dragging === block}
            data-block={block}
            animate:flip={{ duration: motionMs(150) }}
          >
            <div class="row">
              {#if advanced}
                <button
                  type="button"
                  class="grip movable"
                  aria-label={tr(`Mover ${blockText(block).name} (flechas arriba y abajo)`, `Move ${blockText(block).name} (up and down arrows)`)}
                  title={tr("Arrastra para cambiar el orden", "Drag to change the order")}
                  onpointerdown={(e) => startDrag(e, block)}
                  onpointermove={dragMove}
                  onpointerup={endDrag}
                  onpointercancel={endDrag}
                  onkeydown={(e) => keyMove(e, block)}
                >
                  <Icon name="grip" size={14} />
                </button>
              {:else}
                <span class="grip"></span>
              {/if}
              {#if block === "gate"}
                {@render toggle(s.gate, blockText("gate").name, (on) => update({ gate: on }))}
                <div class="name">{blockText("gate").name}<small>{blockText("gate").detail}</small></div>
                <div class="controls">
                  <VozRange
                    value={-s.gateDb}
                    min={-80}
                    max={-20}
                    label={tr("Umbral de la puerta", "Gate threshold")}
                    valueText={dbText(-s.gateDb)}
                    onchange={(v) => update({ gateDb: -v })}
                  />
                  <span class="value">{dbText(-s.gateDb)}</span>
                  <span
                    class="gate-state"
                    class:closed={meters !== null && s.gate && meters.gateDb >= 3}
                    title={tr("La puerta deja pasar el audio cuando hablas y lo corta cuando no", "The gate lets audio through when you talk and cuts it when you don't")}
                  >
                    {#if meters && s.gate}{meters.gateDb >= 3 ? tr("Cerrada", "Closed") : tr("Abierta", "Open")}{/if}
                  </span>
                </div>
                {#if advanced}{@render chevron("gate")}{/if}
              {:else if block === "eq"}
                {@render toggle(s.eq, blockText("eq").name, (on) => update({ eq: on }))}
                <div class="name">{blockText("eq").name}<small>{blockText("eq").detail}</small></div>
                <div class="controls">
                  <button
                    type="button"
                    class="open-eq"
                    title={tr("Abrir el ecualizador", "Open the equalizer")}
                    onclick={() => (eqOpen = true)}
                  >
                    <svg class="mini-eq" viewBox="0 0 120 36" preserveAspectRatio="none" aria-hidden="true">
                      <line x1="0" y1="18" x2="120" y2="18" />
                      <path d={curve} />
                    </svg>
                    <span class="eq-text">
                      <span class="current">
                        {presetName(s.bands, mixer.data?.vozPresets) ?? tr("Personalizado", "Custom")}
                      </span>
                      {tr("Abrir ecualizador", "Open equalizer")}
                    </span>
                  </button>
                </div>
              {:else if block === "deEsser"}
                {@render toggle(s.deess, "De-esser", (on) => update({ deess: on }))}
                <div class="name">
                  {blockText("deEsser").name}<small>{blockText("deEsser").detail}</small>
                </div>
                <div class="controls">
                  <VozRange
                    value={s.deessAmount}
                    min={0}
                    max={100}
                    label={tr("Fuerza del de-esser", "De-esser strength")}
                    valueText="{s.deessAmount} %"
                    onchange={(v) => update({ deessAmount: v })}
                  />
                  <span class="value">{s.deessAmount} %</span>
                  {@render act(meters?.deessDb, s.deess, tr('Cuánto está bajando las "s" ahora', 'How much it is lowering the "s" now'))}
                </div>
              {:else}
                {@render toggle(s.level, blockText("level").name, (on) => update({ level: on }))}
                <div class="name">{blockText("level").name}<small>{blockText("level").detail}</small></div>
                <div class="controls">
                  <VozRange
                    value={s.levelAmount}
                    min={0}
                    max={100}
                    label={tr("Fuerza de Nivelar voz", "Voice leveling strength")}
                    valueText={levelText(s.levelAmount)}
                    onchange={(v) => update({ levelAmount: v })}
                  />
                  <span class="value">{levelText(s.levelAmount)}</span>
                  {@render act(meters?.levelDb, s.level, tr("Cuánto está bajando los picos ahora", "How much it is lowering the peaks now"))}
                </div>
              {/if}
            </div>
            {#if block === "gate"}
              <div class="note">
                {#if detect?.phase === "listening"}
                  <span class="listening">{tr("Quédate en silencio…", "Stay quiet…")} {detect.left}</span>
                {:else}
                  <button
                    type="button"
                    class="link"
                    disabled={!meters}
                    title={meters
                      ? tr("Escucha 3 segundos sin que hables y pone el umbral justo por encima de tu ruido", "Listens for 3 seconds while you're quiet and puts the threshold just above your noise")
                      : tr("Hace falta que llegue audio del micrófono", "Needs audio coming from the microphone")}
                    onclick={detectNoise}
                  >
                    {tr("Detectar mi ruido", "Detect my noise")}
                  </button>
                  {#if detect?.phase === "done"}
                    <span class="hint">
                      {tr("Tu ruido:", "Your noise:")} {dbText(detect.noise)} → {tr("umbral", "threshold")} {dbText(detect.threshold)}
                    </span>
                  {/if}
                {/if}
              </div>
            {/if}
            {#if block === "gate" && advanced && open.gate}
              <div class="details">
                <label>
                  {tr("Abre en", "Opens in")}
                  <VozRange
                    value={s.gateOpenMs}
                    min={1}
                    max={50}
                    label={tr("Tiempo de apertura de la puerta", "Gate opening time")}
                    valueText="{s.gateOpenMs} ms"
                    onchange={(v) => update({ gateOpenMs: v })}
                  />
                  <span>{s.gateOpenMs} ms</span>
                </label>
                <label>
                  {tr("Cierra en", "Closes in")}
                  <VozRange
                    value={s.gateCloseMs}
                    min={20}
                    max={1000}
                    step={10}
                    label={tr("Tiempo de cierre de la puerta", "Gate closing time")}
                    valueText="{s.gateCloseMs} ms"
                    onchange={(v) => update({ gateCloseMs: v })}
                  />
                  <span>{s.gateCloseMs} ms</span>
                </label>
              </div>
            {/if}
          </section>
        {/each}

        <!-- Ganancia -->
        <section class="card" class:off={!s.gain}>
          <div class="row">
            <span class="grip"></span>
            {@render toggle(s.gain, tr("Ganancia", "Gain"), (on) => update({ gain: on }))}
            <div class="name">{tr("Ganancia", "Gain")}<small>{tr("Nivel final", "Final level")}</small></div>
            <div class="controls">
              <div class="seg small" role="group" aria-label={tr("Modo de la ganancia", "Gain mode")}>
                <button
                  type="button"
                  aria-pressed={!s.gainAuto}
                  onclick={() => update({ gainAuto: false })}
                >
                  {tr("Manual", "Manual")}
                </button>
                <button type="button" aria-pressed={s.gainAuto} onclick={() => update({ gainAuto: true })}>
                  {tr("Automática", "Automatic")}
                </button>
              </div>
              {#if s.gainAuto}
                <span class="hint">
                  {tr("objetivo", "target")} {dbText(-s.gainTarget)}{#if meters && s.gain}
                    · {tr("ahora", "now")} {dbText(Math.round(meters.gainDb * 10) / 10)}{/if}
                </span>
              {:else}
                <VozRange
                  value={s.gainDb / 10}
                  min={-12}
                  max={24}
                  step={0.5}
                  label={tr("Ganancia manual", "Manual gain")}
                  valueText={dbText(s.gainDb / 10)}
                  onchange={(v) => update({ gainDb: Math.round(v * 10) })}
                />
                <span class="value">{dbText(s.gainDb / 10)}</span>
              {/if}
            </div>
            {#if advanced && s.gainAuto}{@render chevron("gain")}{/if}
          </div>
          {#if advanced && s.gainAuto && open.gain}
            <div class="details">
              <label>
                {tr("Objetivo", "Target")}
                <VozRange
                  value={-s.gainTarget}
                  min={-30}
                  max={-10}
                  label={tr("Nivel objetivo de la ganancia automática", "Automatic gain target level")}
                  valueText={dbText(-s.gainTarget)}
                  onchange={(v) => update({ gainTarget: -v })}
                />
                <span>{dbText(-s.gainTarget)}</span>
              </label>
            </div>
          {/if}
        </section>

        <!-- Limitador -->
        <section class="card locked">
          <div class="row">
            <span class="grip"></span>
            <span class="lock"><Icon name="lock" size={15} /></span>
            <div class="name">{tr("Limitador", "Limiter")}<small>{tr("Nunca satura", "Never clips")}</small></div>
            <div class="controls">
              <span class="hint">{tr("Siempre activo al final", "Always on at the end")}</span>
              {#if meters}
                <span class="gate-state" class:closed={meters.limiterDb >= 0.5}>
                  {meters.limiterDb >= 0.5 ? tr("Actuando", "Working") : tr("En espera", "Idle")}
                </span>
              {/if}
            </div>
          </div>
        </section>
      </div>
    {/if}

    <footer>
      <span class="privacy">{tr("Mixer no graba ni guarda tu voz: la procesa al vuelo.", "Mixer doesn't record or save your voice: it processes it on the fly.")}</span>
      {#if advanced && settings && settings.order.join() !== RECOMMENDED.join()}
        <button type="button" class="tool" onclick={() => update({ order: [...RECOMMENDED] })}>
          {tr("Orden recomendado", "Recommended order")}
        </button>
      {/if}
      {#if mixer.vozRemoving}
        <span class="hint">{tr("Quitando…", "Removing…")}</span>
      {:else if confirmRemove}
        <span class="confirm">
          {tr("¿Quitar de este micrófono?", "Remove from this microphone?")}
          <button type="button" class="tool" onclick={() => (confirmRemove = false)}>{tr("No", "No")}</button>
          <button type="button" class="tool danger" onclick={remove}>{tr("Quitar", "Remove")}</button>
        </span>
      {:else}
        <button type="button" class="link danger" onclick={() => (confirmRemove = true)}>
          {tr("Quitar de este micrófono…", "Remove from this microphone…")}
        </button>
      {/if}
    </footer>
    {/if}
  </div>
</dialog>

<style>
  dialog {
    padding: 0;
    border: none;
    background: transparent;
    color: var(--text);
    max-width: none;
    max-height: none;
  }

  dialog::backdrop {
    background: var(--backdrop);
  }

  .panel {
    display: flex;
    flex-direction: column;
    width: min(760px, calc(100vw - 32px));
    height: min(784px, calc(100vh - 48px));
    border: 1px solid var(--border);
    border-radius: 12px;
    background: var(--bg-column);
    box-shadow: 0 20px 60px var(--shadow-strong);
    overflow: hidden;
    transition:
      width 160ms ease,
      height 160ms ease;
  }

  .panel.wide {
    width: min(1180px, calc(100vw - 32px));
    height: min(860px, calc(100vh - 48px));
  }

  header,
  .bar,
  footer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-3);
    padding: 12px 18px;
    border-bottom: 1px solid var(--border);
  }

  footer {
    border-top: 1px solid var(--border);
    border-bottom: none;
    justify-content: space-between;
    font-size: 12px;
  }

  h2 {
    margin: 0;
    font-size: 17px;
  }

  .mic {
    overflow: hidden;
    color: var(--text-secondary);
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .active {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-left: auto;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }

  .active.on {
    color: color-mix(in srgb, var(--meter) var(--accent-text-mix), #000);
  }

  .close {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border: none;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
  }

  .close:hover {
    background: var(--overlay-1);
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

  .tool.danger {
    border-color: color-mix(in srgb, var(--danger) 60%, transparent);
    color: var(--danger-text);
  }

  .seg {
    display: flex;
    margin-left: auto;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--overlay-1);
    overflow: hidden;
  }

  .seg button {
    height: 30px;
    padding: 0 12px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }

  .seg button[aria-pressed="true"] {
    background: var(--overlay-3);
    color: var(--text-strong);
    font-weight: 600;
  }

  .seg.small {
    margin-left: 0;
    flex-shrink: 0;
  }

  .seg.small button {
    height: 26px;
    padding: 0 10px;
  }

  .levels {
    display: grid;
    grid-template-columns: auto 1fr 56px auto 1fr 56px;
    align-items: center;
    gap: 8px;
    min-height: 34px;
    padding: 6px 18px;
    border-bottom: 1px solid var(--border);
    font-size: 11px;
  }

  .levels > .hint {
    grid-column: 1 / -1;
  }

  .level-name {
    color: var(--text-secondary);
  }

  .meter {
    position: relative;
    height: 6px;
    border-radius: 3px;
    background: var(--overlay-2);
    overflow: hidden;
  }

  .meter i {
    position: absolute;
    inset: 0 auto 0 0;
    border-radius: 3px;
    background: linear-gradient(90deg, var(--meter) 70%, var(--meter-mid) 88%, var(--meter-high));
    transition: width 60ms linear;
  }

  .level-db {
    font-variant-numeric: tabular-nums;
    text-align: right;
  }

  .act {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    width: 70px;
    height: 16px;
    flex-shrink: 0;
    color: var(--text-faint);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }

  .act i {
    position: absolute;
    inset: 6px auto 6px 0;
    max-width: 30px;
    border-radius: 2px;
    background: color-mix(in srgb, var(--meter) 70%, transparent);
    transition: width 60ms linear;
  }

  .act b {
    font-weight: 500;
  }

  .act.live {
    color: var(--text);
  }

  .gate-state {
    width: 64px;
    flex-shrink: 0;
    color: color-mix(in srgb, var(--meter) var(--accent-text-mix), #000);
    font-size: 11px;
    text-align: right;
  }

  .gate-state.closed {
    color: var(--text-secondary);
  }

  .note {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 0 12px 10px 74px;
    font-size: 12px;
  }

  .note .link {
    padding: 0;
    color: color-mix(in srgb, var(--meter) var(--accent-text-mix), #000);
  }

  .note .link:disabled {
    color: var(--text-faint);
    cursor: default;
    text-decoration: none;
  }

  .listening {
    color: var(--warning-text);
    font-weight: 600;
  }

  .status {
    margin: var(--space-4) 18px;
    color: var(--text-secondary);
  }

  .list {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 18px;
    overflow-y: auto;
    transition: opacity 120ms ease;
  }

  .list.dim {
    opacity: 0.55;
  }

  .card {
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg-window);
  }

  .card.dragging {
    border-color: color-mix(in srgb, var(--meter) 60%, transparent);
    box-shadow: 0 6px 18px var(--shadow-strong);
  }

  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 48px;
    padding: 8px 12px;
  }

  .grip {
    flex-shrink: 0;
    width: 18px;
  }

  .grip.movable {
    display: grid;
    place-items: center;
    height: 26px;
    padding: 0;
    border: none;
    border-radius: 4px;
    background: transparent;
    color: var(--text-faint);
    cursor: grab;
    touch-action: none;
  }

  .grip.movable:hover,
  .grip.movable:focus-visible {
    color: var(--text);
  }

  .dragging .grip.movable {
    cursor: grabbing;
  }

  .name {
    display: flex;
    flex-direction: column;
    width: 170px;
    flex-shrink: 0;
    font-size: 13px;
    font-weight: 600;
  }

  .name small {
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 400;
  }

  .off .name,
  .off .controls {
    opacity: 0.45;
  }

  .controls {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
  }

  .controls :global(input[type="range"]) {
    max-width: 260px;
  }

  .value {
    width: 64px;
    flex-shrink: 0;
    text-align: right;
    font-variant-numeric: tabular-nums;
    font-size: 12px;
  }

  .hint {
    color: var(--text-secondary);
    font-size: 12px;
  }

  .chips {
    gap: 6px;
  }

  .chip {
    height: 28px;
    padding: 0 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--overlay-1);
    color: var(--text-secondary);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }

  .chip[aria-pressed="true"] {
    border-color: color-mix(in srgb, var(--meter) 55%, transparent);
    background: color-mix(in srgb, var(--meter) 15%, transparent);
    color: color-mix(in srgb, var(--meter) var(--accent-text-mix), #000);
  }

  .chevron {
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    border: none;
    border-radius: 4px;
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
    transition: transform 120ms ease;
  }

  .chevron.open {
    transform: rotate(180deg);
  }

  .details {
    display: flex;
    flex-wrap: wrap;
    gap: 18px;
    padding: 0 12px 12px 58px;
  }

  .details label {
    display: grid;
    grid-template-columns: 1fr;
    gap: 4px;
    width: 170px;
    color: var(--text-secondary);
    font-size: 11px;
  }

  .open-eq {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 12px;
    min-width: 0;
    padding: 2px 8px;
    border: 1px solid transparent;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text-secondary);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }

  .open-eq:hover {
    border-color: var(--border);
    background: var(--overlay-1);
    color: var(--text);
  }

  .eq-text {
    display: flex;
    flex-direction: column;
    flex-shrink: 0;
    align-items: flex-end;
    line-height: 1.3;
  }

  .current {
    color: var(--text);
    font-weight: 600;
  }

  .mini-eq {
    width: 100%;
    max-width: 330px;
    height: 36px;
  }

  .mini-eq line {
    stroke: var(--overlay-3);
    stroke-width: 1;
  }

  .mini-eq path {
    fill: none;
    stroke: var(--meter);
    stroke-width: 1.5;
    vector-effect: non-scaling-stroke;
  }

  .lock {
    display: grid;
    place-items: center;
    width: 34px;
    color: var(--warning);
  }

  .privacy {
    color: var(--text-secondary);
  }

  .confirm {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .link {
    border: none;
    background: none;
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }

  .link.danger {
    color: var(--danger-text);
  }

  .link:hover {
    text-decoration: underline;
  }

  /* Interruptores (como en la tarjeta). */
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

  input[role="switch"]:checked {
    background: var(--meter);
  }

  input[role="switch"]:checked::after {
    transform: translateX(14px);
  }

  button:focus-visible,
  input[role="switch"]:focus-visible {
    outline: 2px solid var(--meter);
    outline-offset: 2px;
  }
</style>
