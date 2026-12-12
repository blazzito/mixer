<script lang="ts">
  // Panel de "Mejorar sonido" de una salida (desde Configuración): cada
  // bloque con su interruptor y su ajuste, en el orden en que suenan:
  // ecualizador → Nivelar volumen → Subir volumen → Protección de oídos, y
  // el limitador final, siempre puesto.
  //
  // Los cambios se mandan a Rust mientras se mueven (como mucho cada 80 ms);
  // Rust los valida y el efecto los toma en vivo.
  //
  // Mientras está abierto pide los medidores (~20 veces por segundo): el
  // efecto solo mide mientras alguien los pide, y al cerrar se le avisa.
  import { untrack } from "svelte";
  import { api, type SoundSettings, type VozMeters } from "./api";
  import { curveDb, logFreqs } from "./eqmath";
  import { presetName, SOUND_PRESETS } from "./eqpresets";
  import { locale, tr } from "./i18n.svelte";
  import CopySettings from "./CopySettings.svelte";
  import Icon from "./Icon.svelte";
  import { mixer } from "./mixer.svelte";
  import VozEq from "./VozEq.svelte";
  import VozRange from "./VozRange.svelte";

  let {
    deviceId,
    deviceName,
    onclose,
  }: {
    deviceId: string;
    deviceName: string;
    /** Se cerró el panel (`removed`: se quitó Mejorar sonido de la salida). */
    onclose: (removed: boolean) => void;
  } = $props();

  const SAVE_MS = 80;
  const METERS_MS = 50;

  let dialog: HTMLDialogElement | undefined = $state();
  let settings = $state<SoundSettings | null>(null);
  let loadError = $state<string | null>(null);
  let eqOpen = $state(false);
  let confirmRemove = $state(false);
  let removing = $state(false);

  $effect(() => {
    if (!dialog || dialog.open) return;
    dialog.showModal();
  });

  // La salida no cambia mientras el panel está abierto.
  api
    .getSoundSettings(untrack(() => deviceId))
    .then((s) => (settings = s))
    .catch((e: unknown) => (loadError = String(e)));

  // --- Medidores -------------------------------------------------------------

  let meters = $state<VozMeters | null>(null);
  let watching = true;

  const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

  async function pollMeters(): Promise<void> {
    const id = untrack(() => deviceId);
    while (watching) {
      try {
        const m = await api.getSoundMeters(id);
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
    api.stopSoundMeters().catch(() => {});
  });

  /** Ancho (0-100 %) de un nivel en dBFS, de −60 a 0. */
  const levelPct = (db: number): number => Math.max(0, Math.min(100, ((db + 60) / 60) * 100));

  function dbText(db: number): string {
    const sign = db > 0 ? "+" : db < 0 ? "−" : "";
    return `${sign}${Math.abs(db).toLocaleString(locale(), { maximumFractionDigits: 1 })} dB`;
  }

  function close(removed = false): void {
    compareEnd();
    flush();
    dialog?.close();
    onclose(removed);
  }

  // --- Guardar (con freno: al arrastrar llegan muchos cambios) -------------

  let timer: ReturnType<typeof setTimeout> | undefined;
  let pending = false;

  function send(): void {
    if (!settings) return;
    api.setSoundSettings(deviceId, $state.snapshot(settings)).catch((e: unknown) => mixer.showError(e));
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

  function update(patch: Partial<SoundSettings>): void {
    if (!settings) return;
    Object.assign(settings, patch);
    schedule();
  }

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

  // --- Textos ---------------------------------------------------------------

  function levelText(amount: number): string {
    return amount < 34 ? tr("Suave", "Gentle") : amount < 67 ? tr("Media", "Medium") : tr("Fuerte", "Strong");
  }

  /** Cuánto sube "Subir volumen", en dB, para el título. */
  function boostDb(pct: number): string {
    const db = 20 * Math.log10(pct / 100);
    return `+${db.toLocaleString(locale(), { maximumFractionDigits: 1 })} dB`;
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
    removing = true;
    try {
      await api.removeSound(deviceId);
      close(true);
    } catch (e) {
      mixer.showError(e);
    } finally {
      removing = false;
    }
  }
</script>

{#snippet act(db: number | undefined, on: boolean, title: string)}
  <span class="act" class:live={on && db !== undefined && db >= 1} {title}>
    {#if on && db !== undefined}
      <i style:width="{Math.min(100, (db / 24) * 100)}%"></i>
      <b>{db >= 1 ? `−${Math.round(db)} dB` : "—"}</b>
    {/if}
  </span>
{/snippet}

{#snippet toggle(on: boolean, label: string, onchange: (on: boolean) => void)}
  <input
    type="checkbox"
    role="switch"
    checked={on}
    aria-label={label}
    onchange={(e) => onchange(e.currentTarget.checked)}
  />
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
        kind="sound"
        bands={settings.bands}
        on={settings.eq}
        spectrum={meters?.spectrum ?? null}
        presets={mixer.data?.soundPresets ?? []}
        onchange={(patch) => update(patch)}
        onback={() => (eqOpen = false)}
      />
    {:else}
      <header>
        <h2 id="voz-panel-title">{tr("Mejorar sonido", "Enhance sound")}</h2>
        <span class="device">{deviceName}</span>
        {#if settings}
          <label class="active" class:on={settings.enabled}>
            {settings.enabled ? tr("Activo", "On") : tr("Apagado", "Off")}
            {@render toggle(settings.enabled, tr("Mejorar sonido", "Enhance sound"), (on) => update({ enabled: on }))}
          </label>
        {/if}
        <button type="button" class="close" aria-label={tr("Cerrar", "Close")} onclick={() => close()}>
          <Icon name="close" size={16} />
        </button>
      </header>

      <div class="bar">
        <button
          type="button"
          class="tool"
          class:on={comparing}
          disabled={!settings || (!settings.enabled && !comparing)}
          title={tr("Mantén pulsado para oír el sonido sin la mejora", "Hold to hear the sound without the enhancement")}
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
          kind="sound"
          deviceId={deviceId}
          current={() => (settings ? $state.snapshot(settings) : null)}
          onapply={(s: SoundSettings) => update(s)}
        />
        <span class="hint">{tr("Todo lo que suena por esta salida pasa por aquí.", "Everything playing through this output goes through here.")}</span>
      </div>

      <div class="levels">
        {#if meters}
          {#each [{ name: tr("Entrada", "Input"), db: meters.inputDb }, { name: tr("Salida", "Output"), db: meters.outputDb }] as l (l.name)}
            <span class="level-name">{l.name}</span>
            <span
              class="meter"
              role="meter"
              aria-label={tr(`Nivel de ${l.name.toLowerCase()}`, `${l.name} level`)}
              aria-valuemin={-60}
              aria-valuemax={0}
              aria-valuenow={Math.round(l.db)}
            >
              <i style:width="{levelPct(l.db)}%"></i>
            </span>
            <span class="level-db">{l.db <= -99 ? "—" : dbText(Math.round(l.db))}</span>
          {/each}
        {:else}
          <span class="hint">{tr("Los medidores aparecen cuando algo suena por esta salida.", "The meters show up when something plays through this output.")}</span>
        {/if}
      </div>

      {#if loadError}
        <p class="status">{tr("No se pudieron leer los ajustes:", "Couldn't read the settings:")} {loadError}</p>
      {:else if !settings}
        <p class="status">{tr("Cargando…", "Loading…")}</p>
      {:else}
        {@const s = settings}
        <div class="list" class:dim={!s.enabled}>
          <!-- Ecualizador -->
          <section class="card" class:off={!s.eq}>
            <div class="row">
              {@render toggle(s.eq, tr("Ecualizador", "Equalizer"), (on) => update({ eq: on }))}
              <div class="name">{tr("Ecualizador", "Equalizer")}<small>{tr("8 bandas", "8 bands")}</small></div>
              <div class="controls">
                <button type="button" class="open-eq" title={tr("Abrir el ecualizador", "Open the equalizer")} onclick={() => (eqOpen = true)}>
                  <svg class="mini-eq" viewBox="0 0 120 36" preserveAspectRatio="none" aria-hidden="true">
                    <line x1="0" y1="18" x2="120" y2="18" />
                    <path d={curve} />
                  </svg>
                  <span class="eq-text">
                    <span class="current">
                      {presetName(s.bands, mixer.data?.soundPresets, SOUND_PRESETS) ?? tr("Personalizado", "Custom")}
                    </span>
                    {tr("Abrir ecualizador", "Open equalizer")}
                  </span>
                </button>
              </div>
            </div>
          </section>

          <!-- Nivelar volumen -->
          <section class="card" class:off={!s.level}>
            <div class="row">
              {@render toggle(s.level, tr("Nivelar volumen", "Level volume"), (on) => update({ level: on }))}
              <div class="name">
                {tr("Nivelar volumen", "Level volume")}<small>{tr("Modo noche: lo fuerte baja, lo bajito sube", "Night mode: loud goes down, quiet goes up")}</small>
              </div>
              <div class="controls">
                <VozRange
                  value={s.levelAmount}
                  min={0}
                  max={100}
                  label={tr("Fuerza de Nivelar volumen", "Volume leveling strength")}
                  valueText={levelText(s.levelAmount)}
                  onchange={(v) => update({ levelAmount: v })}
                />
                <span class="value">{levelText(s.levelAmount)}</span>
                {@render act(meters?.levelDb, s.level, tr("Cuánto está bajando lo fuerte ahora", "How much it is lowering the loud parts now"))}
              </div>
            </div>
          </section>

          <!-- Subir volumen -->
          <section class="card" class:off={!s.boost}>
            <div class="row">
              {@render toggle(s.boost, tr("Subir volumen", "Boost volume"), (on) => update({ boost: on }))}
              <div class="name">{tr("Subir volumen", "Boost volume")}<small>{tr("Para lo que suena muy bajo", "For what plays too quietly")}</small></div>
              <div class="controls">
                <VozRange
                  value={s.boostPct}
                  min={100}
                  max={300}
                  step={5}
                  label={tr("Cuánto subir el volumen", "How much to boost the volume")}
                  valueText="{s.boostPct} %"
                  onchange={(v) => update({ boostPct: v })}
                />
                <span class="value" title={boostDb(s.boostPct)}>{s.boostPct} %</span>
                <span class="act"></span>
              </div>
            </div>
          </section>

          <!-- Protección de oídos -->
          <section class="card" class:off={!s.protect}>
            <div class="row">
              {@render toggle(s.protect, tr("Protección de oídos", "Ear protection"), (on) => update({ protect: on }))}
              <div class="name">
                {tr("Protección de oídos", "Ear protection")}<small>{tr("Nada suena más fuerte que el tope", "Nothing plays louder than the ceiling")}</small>
              </div>
              <div class="controls">
                <VozRange
                  value={-s.protectDb}
                  min={-30}
                  max={-1}
                  label={tr("Tope de la protección de oídos", "Ear protection ceiling")}
                  valueText="−{s.protectDb} dB"
                  onchange={(v) => update({ protectDb: -v })}
                />
                <span class="value">−{s.protectDb} dB</span>
                {@render act(meters?.limiterDb, s.protect, tr("Cuánto está bajando para no pasar del tope", "How much it is lowering to stay under the ceiling"))}
              </div>
            </div>
          </section>

          <!-- Limitador -->
          <section class="card">
            <div class="row">
              <span class="lock"><Icon name="lock" size={15} /></span>
              <div class="name">{tr("Limitador", "Limiter")}<small>{tr("Nunca distorsiona", "Never distorts")}</small></div>
              <div class="controls">
                <span class="hint">
                  {tr("Al final: actúa si algo sube el nivel o con la protección de oídos.", "At the end: it acts if something raises the level, or with ear protection.")}
                </span>
                {#if meters}
                  <span class="state" class:idle={meters.limiterDb < 0.5}>
                    {meters.limiterDb >= 0.5 ? tr("Actuando", "Working") : tr("En espera", "Idle")}
                  </span>
                {/if}
              </div>
            </div>
          </section>
        </div>
      {/if}

      <footer>
        <span class="hint">
          {tr("Si un juego usa la salida en modo exclusivo, ese juego suena sin la mejora.", "If a game uses the output in exclusive mode, that game plays without the enhancement.")}
        </span>
        {#if removing}
          <span class="hint">{tr("Quitando…", "Removing…")}</span>
        {:else if confirmRemove}
          <span class="confirm">
            {tr("¿Quitar de esta salida?", "Remove from this output?")}
            <button type="button" class="tool" onclick={() => (confirmRemove = false)}>{tr("No", "No")}</button>
            <button type="button" class="tool danger" onclick={remove}>{tr("Quitar", "Remove")}</button>
          </span>
        {:else}
          <button type="button" class="link danger" onclick={() => (confirmRemove = true)}>
            {tr("Quitar de esta salida…", "Remove from this output…")}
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
    max-height: calc(100vh - 48px);
    border: 1px solid var(--border);
    border-radius: 12px;
    background: var(--bg-column);
    box-shadow: 0 20px 60px var(--shadow-strong);
    overflow: hidden;
    transition: width 160ms ease;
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

  .device {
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

  .status {
    margin: var(--space-4) 18px;
    color: var(--text-secondary);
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

  .state {
    margin-left: auto;
    color: color-mix(in srgb, var(--meter) var(--accent-text-mix), #000);
    font-size: 11px;
  }

  .state.idle {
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

  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 52px;
    padding: 8px 12px;
  }

  .name {
    display: flex;
    flex-direction: column;
    width: 200px;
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
    max-width: 280px;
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

  /* Interruptores (como en Mejorar voz). */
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
