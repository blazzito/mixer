<script lang="ts">
  // Una columna del mezclador (Maestro o un canal): cabecera, salida, slider
  // con medidor, porcentaje + silencio y la zona de apps donde se sueltan.
  import type { Snippet } from "svelte";
  import { flip } from "svelte/animate";
  import type { AppInfo } from "./api";
  import AppChip from "./AppChip.svelte";
  import { drag, DROP_MS } from "./drag.svelte";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";
  import VSlider from "./VSlider.svelte";

  let {
    title,
    icon,
    color,
    volume,
    muted,
    level,
    zone,
    zoneTitle,
    apps,
    device,
    onvolume,
    onmute,
  }: {
    title: string;
    icon: IconName;
    color: string;
    volume: number;
    muted: boolean;
    level: number;
    /** Id de la zona de apps (id de canal o UNASSIGNED). */
    zone: string;
    zoneTitle: string;
    apps: AppInfo[];
    device: Snippet;
    onvolume: (value: number) => void;
    onmute: () => void;
  } = $props();

  const target = $derived(drag.app !== null && drag.over === zone);
  const percent = $derived(Math.round(volume * 100));
</script>

<section class="column" class:muted style:--color={color} aria-label={title}>
  <header>
    <Icon name={icon} size={16} />
    <h2>{title}</h2>
  </header>

  <div class="device">{@render device()}</div>

  <div class="slider">
    <VSlider value={volume} {color} {level} label="Volumen de {title}" onchange={onvolume} />
  </div>

  <div class="controls">
    <span class="percent">{percent}%</span>
    <button
      type="button"
      class="mute"
      class:on={muted}
      aria-pressed={muted}
      aria-label={muted ? `Activar sonido de ${title}` : `Silenciar ${title}`}
      title={muted ? "Activar sonido" : "Silenciar"}
      onclick={onmute}
    >
      <Icon name={muted ? "muted" : "volume"} size={16} />
    </button>
  </div>

  <div class="zone" class:target data-zone={zone}>
    <h3>{zoneTitle}</h3>
    <div class="apps" role="list">
      {#each apps as app (app.exe)}
        <div class="slot" animate:flip={{ duration: DROP_MS }}>
          <AppChip {app} {color} {zone} />
        </div>
      {:else}
        <p class="empty">Arrastra aquí una app</p>
      {/each}
    </div>
  </div>
</section>

<style>
  .column {
    flex: 0 0 208px;
    display: flex;
    flex-direction: column;
    min-height: 0;
    border-radius: var(--radius-column);
    background: var(--bg-column);
    overflow: hidden;
  }

  .column > * {
    transition: opacity 150ms;
  }

  /* Silenciado: se atenúa la columna, pero no el botón (para reactivarlo) ni
     la zona de apps (para que se vea al soltar una app en ella). */
  .muted > :not(.controls, .zone),
  .muted .zone h3 {
    opacity: 0.45;
  }

  .muted .percent {
    opacity: 0.45;
  }

  header {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 44px;
    padding: 0 14px;
    background: var(--bg-header);
    color: var(--color);
  }

  h2 {
    margin: 0;
    overflow: hidden;
    font-size: 12px;
    font-weight: 650;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .device {
    padding: 12px 12px 6px;
  }

  .slider {
    display: flex;
    justify-content: center;
    flex: 0 1 190px;
    min-height: 110px;
    padding: 6px 0;
  }

  .controls {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 4px 14px 10px;
  }

  .percent {
    font-size: 15px;
    font-variant-numeric: tabular-nums;
  }

  .mute {
    display: grid;
    place-items: center;
    width: 32px;
    height: 28px;
    border: 1px solid #323a44;
    border-radius: 6px;
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
  }

  .mute:hover {
    color: var(--text);
    border-color: #46505c;
  }

  .mute:focus-visible {
    outline: 2px solid var(--color);
    outline-offset: 1px;
  }

  .mute.on {
    border-color: #e5484d;
    background: color-mix(in srgb, #e5484d 18%, transparent);
    color: #ff8589;
  }

  .zone {
    flex: 1 1 0;
    display: flex;
    flex-direction: column;
    min-height: 72px;
    margin: 0 8px 8px;
    padding: 8px;
    border: 1px solid transparent;
    border-top-color: #2f3640;
    border-radius: 6px;
    transition:
      background 120ms,
      border-color 120ms;
  }

  .zone.target {
    border-color: var(--color);
    background: color-mix(in srgb, var(--color) 12%, transparent);
  }

  h3 {
    margin: 0 0 8px;
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }

  .apps {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
    min-height: 0;
    overflow-y: auto;
    scrollbar-width: thin;
  }

  .slot {
    max-width: 100%;
  }

  .empty {
    margin: 0;
    color: #5d6673;
    font-size: 12px;
  }
</style>
