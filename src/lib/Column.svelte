<script lang="ts">
  // Una columna del mezclador (Micrófono, Maestro o un canal): cabecera,
  // dispositivo, slider con medidor, porcentaje + silencio y la zona de apps
  // (donde se sueltan, salvo en el Micrófono, que solo las muestra).
  import { tr } from "./i18n.svelte";
  import type { Snippet } from "svelte";
  import { flip } from "svelte/animate";
  import type { AppInfo } from "./api";
  import AppChip from "./AppChip.svelte";
  import { drag, DROP_MS } from "./drag.svelte";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";
  import { mixer } from "./mixer.svelte";
  import { motionMs } from "./motion";
  import { reorder } from "./reorder.svelte";
  import PercentInput from "./PercentInput.svelte";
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
    emptyText,
    zoneFooter,
    apps,
    device,
    onvolume,
    onmute,
    channelId,
    onedit,
    icons = { on: "speaker", off: "muted" },
    dial,
    controls,
    zoneBody,
    inactive = false,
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
    /** Texto de la zona sin apps. */
    emptyText?: string;
    /** Algo más al final de la zona (p. ej. "+2 en silencio"). */
    zoneFooter?: Snippet;
    apps: AppInfo[];
    device: Snippet;
    onvolume: (value: number) => void;
    onmute: () => void;
    /** Solo en los canales (no en Maestro): permite reordenar y editar. */
    channelId?: string;
    onedit?: () => void;
    /** Solo en los canales: marcar el canal que mueve el dial de volumen. */
    dial?: { on: boolean; ontoggle: () => void };
    /** Íconos del botón de silencio: con sonido (`on`) y silenciado (`off`). */
    icons?: { on: IconName; off: IconName };
    /** Más botones junto al de silencio. */
    controls?: Snippet;
    /** Contenido propio de la zona de apps: no admite soltar apps. */
    zoneBody?: Snippet;
    /** Sin dispositivo: slider y botones apagados. */
    inactive?: boolean;
  } = $props();

  // Las apagadas van aparte, plegadas, para que la lista no se haga eterna.
  const open = $derived(apps.filter((app) => app.running));
  const off = $derived(apps.filter((app) => !app.running));
  const showOff = $derived(mixer.showOff.has(zone));
  const target = $derived(!zoneBody && drag.app !== null && drag.over === zone);
  const moving = $derived(channelId !== undefined && reorder.id === channelId);
</script>

<section
  class="column"
  class:muted
  class:inactive
  class:moving
  style:--color={color}
  aria-label={title}
  data-channel={channelId}
>
  <!-- Arrastrar la cabecera reordena los canales (con el mouse). -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <header
    class:movable={channelId !== undefined}
    title={channelId !== undefined ? tr("Arrastra para reordenar", "Drag to reorder") : undefined}
    onpointerdown={channelId !== undefined
      ? (e) => reorder.press(e, channelId)
      : undefined}
  >
    {#if channelId !== undefined}
      <span class="grip" aria-hidden="true"><Icon name="grip" size={14} /></span>
    {/if}
    <Icon name={icon} size={16} />
    <h2>{title}</h2>
    {#if dial}
      <button
        type="button"
        class="dial"
        class:on={dial.on}
        aria-pressed={dial.on}
        aria-label={dial.on
          ? tr(`El dial de volumen mueve ${title}: dejar de usarlo`, `The volume dial moves ${title}: stop using it`)
          : tr(`Hacer que el dial de volumen mueva ${title}`, `Make the volume dial move ${title}`)}
        title={dial.on
          ? tr(
              "El dial y las teclas de volumen mueven este canal (clic para devolverlos al Maestro)",
              "The volume dial and keys move this channel (click to give them back to the Master)",
            )
          : tr(
              "Hacer que el dial y las teclas de volumen muevan este canal",
              "Make the volume dial and keys move this channel",
            )}
        onclick={dial.ontoggle}
      >
        <Icon name="dial" size={16} />
      </button>
    {/if}
    {#if onedit}
      <button
        type="button"
        class="gear"
        aria-label={tr(`Editar ${title}`, `Edit ${title}`)}
        title={tr("Editar canal", "Edit channel")}
        onclick={onedit}
      >
        <Icon name="gear" size={16} />
      </button>
    {/if}
  </header>

  <div class="device">{@render device()}</div>

  <div class="percent" inert={inactive}>
    <PercentInput value={volume} label={tr(`Volumen de ${title}`, `${title} volume`)} onchange={onvolume} />
  </div>

  <div class="slider" inert={inactive}>
    <VSlider value={volume} {color} {level} {muted} label={tr(`Volumen de ${title}`, `${title} volume`)} onchange={onvolume} />
  </div>

  <div class="controls">
    <button
      type="button"
      class="mute"
      class:on={muted}
      disabled={inactive}
      aria-pressed={muted}
      aria-label={muted ? tr(`Activar sonido de ${title}`, `Unmute ${title}`) : tr(`Silenciar ${title}`, `Mute ${title}`)}
      title={muted ? tr("Activar sonido", "Unmute") : tr("Silenciar", "Mute")}
      onclick={onmute}
    >
      <Icon name={muted ? icons.off : icons.on} size={18} />
    </button>
    {@render controls?.()}
  </div>

  <div class="zone" class:target data-zone={zoneBody ? undefined : zone}>
    <h3>{zoneTitle}</h3>
    <div class="apps" role="list">
      {#if zoneBody}
        {@render zoneBody()}
      {:else}
      {#each open as app (app.exe)}
        <div class="slot" animate:flip={{ duration: motionMs(DROP_MS) }}>
          <AppChip {app} {color} {zone} />
        </div>
      {:else}
        <p class="empty">
          {emptyText ??
            (off.length > 0
              ? tr("Ninguna app abierta", "No open apps")
              : tr("Arrastra aquí una app", "Drag an app here"))}
        </p>
      {/each}
      {#if off.length > 0}
        <button
          type="button"
          class="off-toggle"
          aria-expanded={showOff}
          title={off.map((app) => app.name).join(", ")}
          onclick={() => mixer.toggleOff(zone)}
        >
          <span class="arrow" class:down={showOff} aria-hidden="true"><Icon name="chevron" size={12} /></span>
          {tr("Apagadas", "Off")} ({off.length})
        </button>
        {#if showOff}
          {#each off as app (app.exe)}
            <div class="slot" animate:flip={{ duration: motionMs(DROP_MS) }}>
              <AppChip {app} {color} {zone} />
            </div>
          {/each}
        {/if}
      {/if}
      {/if}
      {@render zoneFooter?.()}
    </div>
  </div>
</section>

<style>
  .column {
    flex: 1 1 200px;
    min-width: 200px;
    max-width: 260px;
    height: 100%;
    display: flex;
    flex-direction: column;
    min-height: 0;
    border-top: 3px solid var(--color);
    border-radius: var(--radius-column);
    /* El color del canal baja desde la línea de arriba y se desvanece. */
    background: linear-gradient(
      to bottom,
      color-mix(in srgb, var(--color) 13%, var(--bg-column)) 0,
      color-mix(in srgb, var(--color) 4%, var(--bg-column)) 40%,
      var(--bg-column) 75%
    );
    overflow: hidden;
  }

  .column > * {
    transition: opacity 150ms;
  }

  /* Silenciada: toda la columna al 55 % salvo el botón (para reactivarla).
     La zona de apps recupera el 100 % mientras se suelta algo en ella. */
  .muted > :not(.controls, .zone.target) {
    opacity: 0.55;
  }

  /* Y el degradado de color de la columna se apaga. */
  .column.muted {
    background: var(--bg-column);
  }

  header {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    position: relative;
    height: 44px;
    padding: 0 var(--space-4);
    color: color-mix(in srgb, var(--color) var(--accent-text-mix), #000);
  }

  .movable {
    cursor: grab;
    touch-action: none;
  }

  /* Asa para reordenar: a la izquierda del ícono, solo al pasar el mouse
     (ocupa el margen de la cabecera, así el título no se mueve). */
  .grip {
    position: absolute;
    left: 1px;
    top: 50%;
    display: flex;
    color: var(--text-secondary);
    opacity: 0;
    transform: translateY(-50%);
    transition: opacity 120ms;
  }

  .movable:hover .grip,
  .moving .grip {
    opacity: 1;
  }


  .moving {
    box-shadow:
      0 0 0 2px var(--color),
      0 10px 28px var(--shadow-strong);
  }

  .dial {
    display: grid;
    place-items: center;
    margin-left: auto;
    padding: var(--space-1);
    border: none;
    border-radius: 5px;
    background: transparent;
    color: var(--text-faint);
    cursor: pointer;
  }

  .dial:hover {
    background: var(--overlay-2);
    color: var(--text);
  }

  .dial:focus-visible {
    outline: 2px solid var(--color);
    outline-offset: 1px;
  }

  /* Marcado: con el color del canal. */
  .dial.on {
    background: color-mix(in srgb, var(--color) 20%, transparent);
    color: color-mix(in srgb, var(--color) var(--accent-text-mix), #000);
  }

  /* Con el dial delante, el engranaje ya no empuja a la derecha. */
  .dial + .gear {
    margin-left: 0;
  }

  .gear {
    display: grid;
    place-items: center;
    margin-left: auto;
    margin-right: -8px;
    padding: var(--space-1);
    border: none;
    border-radius: 5px;
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
  }

  .gear:hover {
    background: var(--overlay-2);
    color: var(--text);
  }

  .gear:focus-visible {
    outline: 2px solid var(--color);
    outline-offset: 1px;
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
    padding: var(--space-3) var(--space-3) var(--space-2);
  }

  .percent {
    padding: var(--space-1) var(--space-3) 0;
  }

  /* El slider se queda con todo el alto libre de la columna. */
  .slider {
    display: flex;
    justify-content: center;
    flex: 1 1 0;
    min-height: 120px;
    padding: var(--space-2) 0;
  }

  /* Sin dispositivo: nada que mover (además, `inert` y `disabled`). */
  .inactive :is(.percent, .slider),
  .mute:disabled {
    opacity: 0.4;
  }

  .mute:disabled {
    cursor: default;
  }

  .controls {
    display: flex;
    justify-content: center;
    gap: var(--space-2);
    padding: var(--space-1) var(--space-3) var(--space-3);
  }

  .mute {
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
  }

  .mute:hover {
    color: var(--text);
    border-color: var(--border-hover);
  }

  .mute:focus-visible {
    outline: 2px solid var(--color);
    outline-offset: 1px;
  }

  /* Rojo suave cuando está silenciado. */
  .mute.on {
    border-color: color-mix(in srgb, var(--danger) 70%, transparent);
    background: color-mix(in srgb, var(--danger) 16%, transparent);
    color: var(--danger-text);
  }

  .mute.on:hover {
    background: color-mix(in srgb, var(--danger) 24%, transparent);
    color: var(--danger-text);
  }

  /* Altura fija abajo; con muchas apps, scroll dentro de la zona. */
  .zone {
    flex: 0 0 140px;
    display: flex;
    flex-direction: column;
    min-height: 0;
    margin: 0 var(--space-2) var(--space-2);
    padding: var(--space-2);
    /* Borde punteado tenue que se ilumina al arrastrar algo encima. */
    border: 1px dashed var(--overlay-2);
    border-radius: var(--radius-control);
    transition:
      background 120ms,
      border-color 120ms;
  }

  .zone.target {
    border-color: var(--color);
    background: color-mix(in srgb, var(--color) 12%, transparent);
  }

  h3 {
    margin: 0 0 var(--space-2);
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
    gap: var(--space-2);
    min-height: 0;
    overflow-y: auto;
  }

  .slot {
    max-width: 100%;
  }

  .off-toggle {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--space-1);
    padding: 2px var(--space-2) 2px 0;
    border: none;
    border-radius: 5px;
    background: transparent;
    color: var(--text-secondary);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }

  .off-toggle:hover {
    color: var(--text);
  }

  .off-toggle:focus-visible {
    outline: 2px solid var(--color);
    outline-offset: -2px;
  }

  .arrow {
    display: flex;
    transform: rotate(-90deg);
  }

  .arrow.down {
    transform: none;
  }

  .empty {
    margin: 0;
    color: var(--text-faint);
    font-size: 12px;
  }
</style>
