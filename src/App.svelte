<script lang="ts">
  // Mezclador: columna Micrófono, columna Maestro (con las apps sin asignar)
  // y una por canal.
  import { tr } from "./lib/i18n.svelte";
  import { onMount } from "svelte";
  import { flip } from "svelte/animate";
  import ChannelEditor from "./lib/ChannelEditor.svelte";
  import NotesDialog from "./lib/NotesDialog.svelte";
  import ResetDialog from "./lib/ResetDialog.svelte";
  import SettingsDialog from "./lib/SettingsDialog.svelte";
  import TitleBar from "./lib/TitleBar.svelte";
  import UpdateDialog from "./lib/UpdateDialog.svelte";
  import UpdateNotice from "./lib/UpdateNotice.svelte";
  import { updates } from "./lib/updates.svelte";
  import Column from "./lib/Column.svelte";
  import DeviceSelect from "./lib/DeviceSelect.svelte";
  import DragLayer from "./lib/DragLayer.svelte";
  import EffectsNotice from "./lib/EffectsNotice.svelte";
  import MicColumn from "./lib/MicColumn.svelte";
  import { api } from "./lib/api";
  import { drag } from "./lib/drag.svelte";
  import Icon from "./lib/Icon.svelte";
  import { shortDeviceName } from "./lib/devices";
  import { iconOrDefault } from "./lib/icons";
  import { MAX_CHANNELS, mixer, UNASSIGNED } from "./lib/mixer.svelte";
  import { motionMs, reducedMotion } from "./lib/motion";
  import { reorder } from "./lib/reorder.svelte";

  const MASTER_COLOR = "#6b7cff";
  const MOVE_MS = 150;

  const unassigned = $derived(mixer.unassigned());

  /** Canal abierto en el editor. */
  let editing = $state<string | null>(null);
  const editingChannel = $derived(mixer.data?.channels.find((c) => c.id === editing) ?? null);

  // Si el canal en edición desaparece (p. ej. al recargar el estado), se
  // olvida: un canal nuevo que reciba su id no debe abrir el editor solo.
  $effect(() => {
    if (editing !== null && mixer.data && !editingChannel) editing = null;
  });
  let board: HTMLElement | undefined = $state();

  // Flechas a los lados cuando hay columnas fuera de la vista.
  let hiddenLeft = $state(false);
  let hiddenRight = $state(false);

  function updateHidden(): void {
    if (!board) return;
    hiddenLeft = board.scrollLeft > 4;
    hiddenRight = board.scrollLeft + board.clientWidth < board.scrollWidth - 4;
  }

  function scrollToEdge(end: boolean): void {
    board?.scrollTo({
      left: end ? board.scrollWidth : 0,
      behavior: reducedMotion() ? "auto" : "smooth",
    });
  }

  $effect(() => {
    const element = board;
    if (!element) return;
    const observer = new ResizeObserver(updateHidden);
    observer.observe(element);
    element.addEventListener("scroll", updateHidden, { passive: true });
    return () => {
      observer.disconnect();
      element.removeEventListener("scroll", updateHidden);
    };
  });

  // Al añadir, borrar o reordenar canales cambia el ancho del contenido.
  $effect(() => {
    void mixer.data?.channels.length;
    requestAnimationFrame(updateHidden);
  });

  async function addChannel(): Promise<void> {
    const id = await mixer.createChannel();
    if (id === null) return;
    editing = id;
    // Que se vea la columna nueva aunque haya scroll horizontal.
    requestAnimationFrame(() => board?.scrollTo({
        left: board.scrollWidth,
        behavior: reducedMotion() ? "auto" : "smooth",
      }));
  }

  // Tema elegido en la configuración (los colores están en theme.css).
  $effect(() => {
    document.documentElement.dataset.theme = mixer.data?.settings.theme ?? "dark";
  });

  // Cursor de "agarrando" en toda la ventana mientras se arrastra una app.
  $effect(() => {
    document.body.classList.toggle("dragging", drag.app !== null || reorder.id !== null);
  });

  onMount(() => {
    // Rust muestra la ventana cuando ya está pintada con su tema (sin
    // destello oscuro en el tema claro), aunque la carga falle.
    void mixer.start().finally(() => {
      requestAnimationFrame(() => requestAnimationFrame(() => void api.windowReady()));
    });
    return () => mixer.stop();
  });
</script>

<TitleBar />

{#if mixer.data}
  {@const data = mixer.data}
  <div class="app">
    {#if data.warnings.length > 0 || data.devices.length === 0 || mixer.effectsNotice || updates.found}
      <div class="warnings">
        {#if data.devices.length === 0}
          <div class="warning" role="status">
            <Icon name="warning" size={15} />
            <span>
              {tr(
                "No hay salidas de audio conectadas. Conecta unos altavoces o auriculares.",
                "No audio outputs connected. Plug in speakers or headphones.",
              )}
            </span>
          </div>
        {/if}
        <UpdateNotice />
        <EffectsNotice dismissable />
        {#each data.warnings as warning, i (i)}
          <div class="warning" role="status">
            <Icon name="warning" size={15} />
            <span>{warning}</span>
            <button type="button" aria-label={tr("Cerrar aviso", "Close notice")} onclick={() => mixer.dismissWarning(i)}>
              <Icon name="close" size={14} />
            </button>
          </div>
        {/each}
      </div>
    {/if}

    <main class="workspace">
      <!-- Solo esto se desplaza; la franja de botones queda fija a la derecha. -->
      <div class="lane">
      {#if hiddenLeft}
        <button
          type="button"
          class="scroll-hint left"
          title={tr("Ir al principio", "Go to the start")}
          aria-label={tr("Ir al principio", "Go to the start")}
          onclick={() => scrollToEdge(false)}
        >
          <Icon name="chevron" size={18} />
        </button>
      {/if}
      {#if hiddenRight}
        <button
          type="button"
          class="scroll-hint right"
          title={tr("Hay más canales: ir al final", "More channels: go to the end")}
          aria-label={tr("Hay más canales: ir al final", "More channels: go to the end")}
          onclick={() => scrollToEdge(true)}
        >
          <Icon name="chevron" size={18} />
        </button>
      {/if}
      <div class="board" bind:this={board}>
      <MicColumn />

      <Column
        title={tr("Maestro", "Master")}
        icon="sliders"
        color={MASTER_COLOR}
        volume={data.master.volume ?? 0}
        muted={data.master.muted}
        level={mixer.levels.master}
        inactive={data.master.volume === null}
        zone={UNASSIGNED}
        zoneTitle={tr("Sin asignar", "Unassigned")}
        emptyText={unassigned.silent.length > 0
          ? tr("Ninguna app sin asignar está sonando", "No unassigned app is playing")
          : tr("Aquí aparecen las apps cuando reproducen sonido", "Apps show up here when they play sound")}
        apps={unassigned.shown}
        onvolume={(v) => mixer.setMasterVolume(v)}
        onmute={() => mixer.toggleMasterMute()}
      >
        {#snippet zoneFooter()}
          {#if unassigned.silent.length > 0}
            <button
              type="button"
              class="silent-toggle"
              title={unassigned.silent.map((a) => a.name).join(", ")}
              onclick={() => (mixer.showSilent = true)}
            >
              +{unassigned.silent.length} {tr("en silencio", "silent")}
            </button>
          {:else if mixer.showSilent}
            <button type="button" class="silent-toggle" onclick={() => (mixer.showSilent = false)}>
              {tr("Ocultar las que no suenan", "Hide the silent ones")}
            </button>
          {/if}
        {/snippet}
        {#snippet device()}
          {@const output = mixer.defaultDeviceName()}
          {@const available = data.master.volume !== null}
          <div
            class="default-device"
            title={!available
              ? output
                ? tr(`Windows no deja leer el volumen de ${output}`, `Windows won't let Mixer read the volume of ${output}`)
                : tr("No hay ninguna salida de audio predeterminada", "There is no default audio output")
              : tr(
                  `Volumen de Windows de la salida predeterminada${output ? `: ${output}` : ""}. Los canales con otra salida no cambian con el Maestro.`,
                  `Windows volume of the default output${output ? `: ${output}` : ""}. Channels on another output don't change with the Master.`,
                )}
          >
            <Icon name={available ? "windows" : "warning"} size={15} />
            <span>
              {output
                ? shortDeviceName(output)
                : available
                  ? tr("Salida predeterminada", "Default output")
                  : tr("Sin salida", "No output")}
            </span>
          </div>
        {/snippet}
      </Column>

      {#each data.channels as channel (channel.id)}
        <div class="slot" animate:flip={{ duration: motionMs(MOVE_MS) }}>
        <Column
          title={channel.name}
          icon={iconOrDefault(channel.icon)}
          color={channel.color}
          volume={channel.volume}
          muted={channel.muted}
          level={mixer.levels.channels[channel.id] ?? 0}
          zone={channel.id}
          zoneTitle={tr("Aplicaciones", "Apps")}
          apps={mixer.appsIn(channel.id)}
          onvolume={(v) => mixer.setChannelVolume(channel.id, v)}
          onmute={() => mixer.toggleChannelMute(channel.id)}
          channelId={channel.id}
          onedit={() => (editing = channel.id)}
          dial={{
            on: data.dialChannelId === channel.id,
            ontoggle: () =>
              mixer.setDialChannel(data.dialChannelId === channel.id ? null : channel.id),
          }}
        >
          {#snippet device()}
            <DeviceSelect {channel} />
          {/snippet}
        </Column>
        </div>
      {/each}
      </div>
      </div>

      <div class="rail">
        <button
          type="button"
          class="add"
          disabled={!mixer.canAddChannel() || mixer.creating}
          title={mixer.canAddChannel()
            ? tr("Añadir canal", "Add channel")
            : tr(`Máximo ${MAX_CHANNELS} canales`, `At most ${MAX_CHANNELS} channels`)}
          onclick={addChannel}
        >
          <Icon name="plus" size={18} />
          <span class="add-label">{tr("Añadir canal", "Add channel")}</span>
        </button>
        <button
          type="button"
          class="settings"
          title={tr("Configuración", "Settings")}
          aria-label={tr("Configuración", "Settings")}
          onclick={() => (mixer.settingsOpen = true)}
        >
          <Icon name="gear" size={18} />
        </button>
      </div>
    </main>

    {#if editingChannel}
      {#key editingChannel.id}
        <ChannelEditor channel={editingChannel} onclose={() => (editing = null)} />
      {/key}
    {/if}

    {#if mixer.settingsOpen}
      <SettingsDialog />
    {/if}

    {#if mixer.confirmingReset}
      <ResetDialog />
    {/if}

    {#if data.updateNotes}
      <NotesDialog notes={data.updateNotes} />
    {/if}
  </div>
{:else if mixer.loadError}
  <p class="status">{tr("No se pudo cargar el mezclador:", "Couldn't load the mixer:")} {mixer.loadError}</p>
{:else}
  <p class="status">{tr("Cargando…", "Loading…")}</p>
{/if}

<DragLayer />

{#if mixer.error}
  <div class="toast" role="alert">
    <span>{mixer.error}</span>
    <button type="button" aria-label={tr("Cerrar", "Close")} onclick={() => mixer.dismissError()}>
      <Icon name="close" size={14} />
    </button>
  </div>
{/if}

<!-- Fuera del {#if}: la bandeja puede buscar actualizaciones aunque el mezclador no cargue. -->
<UpdateDialog />

<style>
  /* Debajo de la barra de título propia. */
  .app {
    display: flex;
    flex-direction: column;
    height: calc(100vh - var(--titlebar-h));
  }

  .workspace {
    flex: 1;
    display: flex;
    gap: var(--space-3);
    min-height: 0;
    padding: var(--space-4);
  }

  .lane {
    position: relative;
    flex: 1;
    display: flex;
    min-width: 0;
  }

  /* Flechas sobre los bordes cuando hay columnas fuera de la vista. */
  .scroll-hint {
    position: absolute;
    top: 50%;
    z-index: 5;
    display: grid;
    place-items: center;
    width: 30px;
    height: 64px;
    padding: 0;
    border: 1px solid var(--border-hover);
    border-radius: var(--radius-pill);
    background: var(--bg-glass);
    backdrop-filter: blur(8px);
    color: var(--text);
    box-shadow: 0 4px 14px var(--shadow-strong);
    cursor: pointer;
    transform: translateY(-50%);
    transition:
      background 120ms,
      border-color 120ms;
  }

  .scroll-hint.left {
    left: 2px;
  }

  .scroll-hint.right {
    right: 2px;
  }

  .scroll-hint.left :global(svg) {
    transform: rotate(90deg);
  }

  .scroll-hint.right :global(svg) {
    transform: rotate(-90deg);
  }

  .scroll-hint:hover {
    border-color: var(--master);
    background: var(--bg-column);
  }

  .scroll-hint:focus-visible {
    outline: 2px solid var(--master);
    outline-offset: 2px;
  }

  /* El margen negativo con su padding deja ver los anillos de foco de las
     columnas sin que el scroll los recorte. */
  .board {
    flex: 1;
    display: flex;
    gap: var(--space-3);
    min-width: 0;
    margin: -4px;
    padding: 4px;
    overflow-x: auto;
    overflow-y: hidden;
  }

  /* Las columnas se reparten el ancho (200-260 px); solo si no caben aparece
     el scroll horizontal. */
  .slot {
    display: flex;
    flex: 1 1 200px;
    min-width: 200px;
    max-width: 260px;
  }

  /* Franja de la derecha: "Añadir canal" arriba y la configuración abajo. */
  .rail {
    flex: 0 0 48px;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .settings {
    flex: 0 0 48px;
    border: 1px solid var(--border);
    border-radius: var(--radius-column);
    background: var(--bg-column);
    color: var(--text-secondary);
    transition:
      color 120ms,
      border-color 120ms;
  }

  .settings:hover {
    border-color: var(--border-hover);
    background: var(--bg-column);
    color: var(--text);
  }

  .settings:focus-visible {
    outline: 2px solid var(--master);
    outline-offset: 2px;
  }

  /* Columna "Añadir": discreta; al pasar el mouse se ilumina y dice qué hace. */
  .add {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-3);
    padding: 0;
    border: 1px dashed var(--overlay-2);
    border-radius: var(--radius-column);
    background: transparent;
    color: var(--overlay-4);
    font: inherit;
    font-size: 11px;
    cursor: pointer;
    transition:
      color 120ms,
      border-color 120ms,
      background 120ms;
  }

  .add-label {
    writing-mode: vertical-rl;
    transform: rotate(180deg);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    white-space: nowrap;
    opacity: 0;
    transition: opacity 120ms;
  }

  .add:hover:not(:disabled),
  .add:focus-visible {
    border-color: color-mix(in srgb, var(--master) 70%, transparent);
    background: color-mix(in srgb, var(--master) 8%, transparent);
    color: var(--text);
  }

  .add:hover:not(:disabled) .add-label,
  .add:focus-visible .add-label {
    opacity: 1;
  }

  .add:focus-visible {
    outline: 2px solid var(--master);
    outline-offset: 2px;
  }

  .add:disabled {
    opacity: 0.4;
    cursor: default;
  }

  .silent-toggle {
    display: inline;
    padding: var(--space-1) var(--space-1);
    margin-left: -4px;
    color: var(--text-secondary);
    font: inherit;
    font-size: 12px;
  }

  .silent-toggle:hover {
    color: var(--text);
  }

  .silent-toggle:focus-visible {
    outline: 2px solid var(--master);
    outline-offset: 1px;
  }

  .default-device {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    height: 32px;
    padding: 0 var(--space-3);
    overflow: hidden;
    border: 1px solid transparent;
    color: var(--text-secondary);
    font-size: 12.5px;
    white-space: nowrap;
  }

  .default-device span {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .warnings {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-4) 0;
  }

  .warning {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border: 1px solid color-mix(in srgb, var(--warning) 35%, transparent);
    border-radius: var(--radius-control);
    background: color-mix(in srgb, var(--warning) 10%, var(--bg-window));
    color: var(--warning-text);
    font-size: 12.5px;
  }

  .warning span {
    flex: 1;
  }

  button {
    display: grid;
    place-items: center;
    padding: var(--space-1);
    border: none;
    border-radius: 4px;
    background: transparent;
    color: inherit;
    cursor: pointer;
  }

  button:hover {
    background: var(--overlay-2);
  }

  .status {
    margin: var(--space-6);
    color: var(--text-secondary);
  }

  .toast {
    position: fixed;
    left: 50%;
    bottom: 16px;
    z-index: 50;
    display: flex;
    align-items: center;
    gap: var(--space-3);
    max-width: 80vw;
    padding: var(--space-2) var(--space-2) var(--space-2) var(--space-4);
    border: 1px solid color-mix(in srgb, var(--danger) 40%, transparent);
    border-radius: 8px;
    background: color-mix(in srgb, var(--danger) 12%, var(--bg-window));
    color: var(--danger-text);
    font-size: 13px;
    transform: translateX(-50%);
    box-shadow: 0 6px 18px var(--shadow-strong);
  }
</style>
