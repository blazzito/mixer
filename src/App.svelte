<script lang="ts">
  // Mezclador: columna Maestro (con las apps sin asignar) y una por canal.
  import { onMount } from "svelte";
  import Column from "./lib/Column.svelte";
  import DeviceSelect from "./lib/DeviceSelect.svelte";
  import DragLayer from "./lib/DragLayer.svelte";
  import { drag } from "./lib/drag.svelte";
  import Icon from "./lib/Icon.svelte";
  import { iconOrDefault } from "./lib/icons";
  import { mixer, UNASSIGNED } from "./lib/mixer.svelte";

  const MASTER_COLOR = "#6b7cff";

  /** El Maestro escala todo: su medidor muestra el pico más alto. */
  const masterLevel = $derived(
    Math.max(mixer.levels.unassigned, ...Object.values(mixer.levels.channels)),
  );

  // Cursor de "agarrando" en toda la ventana mientras se arrastra una app.
  $effect(() => {
    document.body.classList.toggle("dragging", drag.app !== null);
  });

  onMount(() => {
    void mixer.start();
    return () => mixer.stop();
  });
</script>

{#if mixer.data}
  {@const data = mixer.data}
  <div class="app">
    {#if data.warnings.length > 0}
      <div class="warnings">
        {#each data.warnings as warning, i (i)}
          <div class="warning" role="status">
            <Icon name="warning" size={15} />
            <span>{warning}</span>
            <button type="button" aria-label="Cerrar aviso" onclick={() => mixer.dismissWarning(i)}>
              <Icon name="close" size={14} />
            </button>
          </div>
        {/each}
      </div>
    {/if}

    <main class="board">
      <Column
        title="Maestro"
        icon="sliders"
        color={MASTER_COLOR}
        volume={data.master.volume}
        muted={data.master.muted}
        level={masterLevel}
        zone={UNASSIGNED}
        zoneTitle="Sin asignar"
        apps={mixer.appsIn(null)}
        onvolume={(v) => mixer.setMasterVolume(v)}
        onmute={() => mixer.toggleMasterMute()}
      >
        {#snippet device()}
          <div class="default-device" title="Salida predeterminada de Windows">
            {mixer.defaultDeviceName() ?? "Sin salida predeterminada"}
          </div>
        {/snippet}
      </Column>

      {#each data.channels as channel (channel.id)}
        <Column
          title={channel.name}
          icon={iconOrDefault(channel.icon)}
          color={channel.color}
          volume={channel.volume}
          muted={channel.muted}
          level={mixer.levels.channels[channel.id] ?? 0}
          zone={channel.id}
          zoneTitle="Aplicaciones"
          apps={mixer.appsIn(channel.id)}
          onvolume={(v) => mixer.setChannelVolume(channel.id, v)}
          onmute={() => mixer.toggleChannelMute(channel.id)}
        >
          {#snippet device()}
            <DeviceSelect {channel} />
          {/snippet}
        </Column>
      {/each}
    </main>
  </div>
{:else if mixer.loadError}
  <p class="status">No se pudo cargar el mezclador: {mixer.loadError}</p>
{:else}
  <p class="status">Cargando…</p>
{/if}

<DragLayer />

{#if mixer.error}
  <div class="toast" role="alert">
    <span>{mixer.error}</span>
    <button type="button" aria-label="Cerrar" onclick={() => mixer.dismissError()}>
      <Icon name="close" size={14} />
    </button>
  </div>
{/if}

<style>
  .app {
    display: flex;
    flex-direction: column;
    height: 100vh;
  }

  .board {
    flex: 1;
    display: flex;
    gap: 12px;
    min-height: 0;
    padding: 16px;
    overflow-x: auto;
    overflow-y: hidden;
    scrollbar-width: thin;
    scrollbar-color: #3a424d transparent;
  }

  .default-device {
    display: flex;
    align-items: center;
    height: 32px;
    padding: 0 10px;
    overflow: hidden;
    border: 1px solid transparent;
    color: var(--text-secondary);
    font-size: 12.5px;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .warnings {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 12px 16px 0;
  }

  .warning {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border: 1px solid #5c4a1f;
    border-radius: 6px;
    background: #2b2618;
    color: #f6d58b;
    font-size: 12.5px;
  }

  .warning span {
    flex: 1;
  }

  button {
    display: grid;
    place-items: center;
    padding: 4px;
    border: none;
    border-radius: 4px;
    background: transparent;
    color: inherit;
    cursor: pointer;
  }

  button:hover {
    background: rgb(255 255 255 / 0.08);
  }

  .status {
    margin: 24px;
    color: var(--text-secondary);
  }

  .toast {
    position: fixed;
    left: 50%;
    bottom: 16px;
    z-index: 50;
    display: flex;
    align-items: center;
    gap: 10px;
    max-width: 80vw;
    padding: 8px 8px 8px 14px;
    border: 1px solid #6b2a2d;
    border-radius: 8px;
    background: #2d1a1c;
    color: #ffb3b5;
    font-size: 13px;
    transform: translateX(-50%);
    box-shadow: 0 6px 18px rgb(0 0 0 / 0.4);
  }
</style>
