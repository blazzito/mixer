<script lang="ts">
  // Mezclador pequeño (clic en el icono de la bandeja): Maestro y canales con
  // nombre, volumen y silencio, nada más. Comparte el store con la ventana
  // grande; Rust lo coloca junto a la bandeja y lo oculta al perder el foco.

  import { tr } from "./lib/i18n.svelte";
  import { onMount, tick } from "svelte";
  import { api, events } from "./lib/api";
  import Icon from "./lib/Icon.svelte";
  import { mixer } from "./lib/mixer.svelte";
  import VSlider from "./lib/VSlider.svelte";

  const MASTER_COLOR = "#6b7cff";

  let root: HTMLElement | undefined = $state();
  const data = $derived(mixer.data);
  const master = $derived(mixer.data?.master);

  $effect(() => {
    document.documentElement.dataset.theme = data?.settings.theme ?? "dark";
  });

  /** Pide a Rust que se muestre con el tamaño de lo que pintó. */
  async function ready(): Promise<void> {
    await tick();
    if (!root) return;
    const { width, height } = root.getBoundingClientRect();
    api.miniReady(Math.ceil(width), Math.ceil(height)).catch(() => {});
  }

  onMount(() => {
    document.documentElement.classList.add("mini");
    let unlisten: (() => void) | undefined;
    void (async () => {
      await mixer.start();
      unlisten = await events.onMiniOpen(() => {
        mixer.refresh().then(ready, ready);
      });
      await ready();
    })();
    const onkeydown = (e: KeyboardEvent) => {
      if (e.key === "Escape") api.miniClose().catch(() => {});
    };
    window.addEventListener("keydown", onkeydown);
    return () => {
      window.removeEventListener("keydown", onkeydown);
      unlisten?.();
      mixer.stop();
    };
  });

  function percent(volume: number): string {
    return `${Math.round(volume * 100)}%`;
  }
</script>

<div class="mini" bind:this={root}>
  <header>
    <span class="title">Mixer</span>
    <button type="button" class="link" onclick={() => api.miniOpenMain()}>
      {tr("Abrir Mixer", "Open Mixer")}
    </button>
    <button
      type="button"
      class="close"
      title={tr("Cerrar", "Close")}
      aria-label={tr("Cerrar", "Close")}
      onclick={() => api.miniClose()}
    >
      <Icon name="close" size={12} />
    </button>
  </header>

  {#if data && master}
    <div class="strips">
      <div class="strip master" class:inactive={master.volume === null}>
        <span class="name" style:color={MASTER_COLOR}>{tr("Maestro", "Master")}</span>
        <span class="pct">{master.volume === null ? "—" : percent(master.volume)}</span>
        <div class="slider">
          <VSlider
            value={master.volume ?? 0}
            color={MASTER_COLOR}
            muted={master.muted}
            label={tr("Volumen del Maestro", "Master volume")}
            onchange={(v) => mixer.setMasterVolume(v)}
          />
        </div>
        <button
          type="button"
          class="mute"
          class:on={master.muted}
          disabled={master.volume === null}
          title={master.muted ? tr("Quitar silencio", "Unmute") : tr("Silenciar", "Mute")}
          aria-label={master.muted
            ? tr("Quitar silencio al Maestro", "Unmute the Master")
            : tr("Silenciar el Maestro", "Mute the Master")}
          aria-pressed={master.muted}
          onclick={() => mixer.toggleMasterMute()}
        >
          <Icon name={master.muted ? "muted" : "speaker"} size={14} />
        </button>
      </div>

      {#each data.channels as channel (channel.id)}
        <div class="strip">
          <span class="name" style:color={channel.color} title={channel.name}>{channel.name}</span>
          <span class="pct">{percent(channel.volume)}</span>
          <div class="slider">
            <VSlider
              value={channel.volume}
              color={channel.color}
              muted={channel.muted}
              label={tr(`Volumen de ${channel.name}`, `${channel.name} volume`)}
              onchange={(v) => mixer.setChannelVolume(channel.id, v)}
            />
          </div>
          <button
            type="button"
            class="mute"
            class:on={channel.muted}
            title={channel.muted ? tr("Quitar silencio", "Unmute") : tr("Silenciar", "Mute")}
            aria-label={channel.muted
              ? tr(`Quitar silencio a ${channel.name}`, `Unmute ${channel.name}`)
              : tr(`Silenciar ${channel.name}`, `Mute ${channel.name}`)}
            aria-pressed={channel.muted}
            onclick={() => mixer.toggleChannelMute(channel.id)}
          >
            <Icon name={channel.muted ? "muted" : "speaker"} size={14} />
          </button>
        </div>
      {/each}
    </div>
  {:else if mixer.loadError}
    <p class="error">{mixer.loadError}</p>
  {/if}
</div>

<style>
  /* Ventana sin transparencia: fondo sólido (la grande usa Mica). */
  :global(html.mini),
  :global(html.mini body) {
    background: var(--bg-window);
    height: auto;
  }

  /* Ancho natural aunque la ventana aún sea más estrecha: es lo que se mide
     para ajustarla (si no, nunca crecería al añadir canales). */
  .mini {
    width: max-content;
    display: inline-flex;
    flex-direction: column;
    color: var(--text);
    font-family: "Segoe UI Variable", "Segoe UI", sans-serif;
    border: 1px solid var(--border);
  }

  header {
    display: flex;
    align-items: center;
    gap: var(--space-2, 8px);
    padding: 6px 6px 4px 12px;
    font-size: 12px;
  }

  .title {
    flex: 1;
    color: var(--text-secondary);
  }

  .link {
    border: 0;
    background: none;
    padding: 2px 6px;
    border-radius: var(--radius-control);
    color: var(--master);
    font: inherit;
    cursor: pointer;
  }

  .link:hover,
  .link:focus-visible {
    background: var(--bg-column);
  }

  .close {
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border: 0;
    border-radius: var(--radius-control);
    background: none;
    color: var(--text-secondary);
    cursor: pointer;
  }

  .close:hover,
  .close:focus-visible {
    background: var(--danger);
    color: var(--on-accent);
  }

  .strips {
    display: flex;
    gap: 2px;
    padding: 2px 10px 12px;
  }

  .strip {
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    width: 72px;
    padding: 8px 0 6px;
    border-radius: var(--radius-column);
  }

  .strip.master {
    margin-right: 6px;
    background: var(--bg-column);
  }

  .strip.inactive .slider {
    opacity: 0.4;
    pointer-events: none;
  }

  .name {
    max-width: 66px;
    overflow: hidden;
    font-size: 11px;
    font-weight: 600;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .pct {
    color: var(--text-secondary);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }

  .slider {
    height: 170px;
  }

  .mute {
    display: grid;
    place-items: center;
    width: 30px;
    height: 26px;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--bg-header);
    color: var(--text-secondary);
    cursor: pointer;
  }

  .mute:hover:not(:disabled),
  .mute:focus-visible {
    border-color: var(--border-hover);
    color: var(--text);
  }

  .mute.on {
    border-color: color-mix(in srgb, var(--danger) 50%, transparent);
    background: color-mix(in srgb, var(--danger) 18%, transparent);
    color: var(--danger-text);
  }

  .mute:disabled {
    opacity: 0.4;
    cursor: default;
  }

  .error {
    max-width: 260px;
    margin: 8px 12px 12px;
    color: var(--danger-text);
    font-size: 12px;
  }
</style>
