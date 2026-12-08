<script lang="ts">
  // Barra de título propia (la de Windows está desactivada en tauri.conf.json).
  // Arrastrar la barra mueve la ventana; doble clic maximiza o restaura.
  // Los botones usan comandos propios de Mixer, sin permisos de ventana de Tauri.
  import { tr } from "./i18n.svelte";
  import { onMount } from "svelte";
  import { api, events } from "./api";
  import Icon from "./Icon.svelte";

  let maximized = $state(false);

  onMount(() => {
    api.windowIsMaximized().then(
      (m) => (maximized = m),
      () => {},
    );
    const unlisten = events.onMaximized((m) => (maximized = m));
    return () => void unlisten.then((stop) => stop());
  });

  // Igual que el drag.js de Tauri: `detail` cuenta los clics en mousedown
  // (en pointerdown siempre vale 0).
  function onmousedown(e: MouseEvent): void {
    if (e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
    if (e.detail !== 1 && e.detail !== 2) return;
    e.preventDefault();
    if (e.detail === 2) void api.windowToggleMaximize();
    else void api.windowStartDrag();
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<!-- La barra solo sirve para arrastrar con el mouse; con teclado, Windows ya
     ofrece Win+Flechas, y los botones son accesibles. -->
<header class="titlebar" {onmousedown}>
  <span class="logo" aria-hidden="true"><Icon name="sliders" size={14} /></span>
  <span class="title">Mixer</span>

  <div class="controls">
    <button
      type="button"
      class="minimize"
      aria-label={tr("Minimizar", "Minimize")}
      title={tr("Minimizar", "Minimize")}
      onclick={() => api.windowMinimize()}
    >
      <Icon name="minimize" size={16} />
    </button>
    <button
      type="button"
      class="maximize"
      aria-label={maximized ? tr("Restaurar", "Restore") : tr("Maximizar", "Maximize")}
      title={maximized ? tr("Restaurar", "Restore") : tr("Maximizar", "Maximize")}
      onclick={() => api.windowToggleMaximize()}
    >
      <Icon name={maximized ? "restore" : "maximize"} size={16} />
    </button>
    <button
      type="button"
      class="close"
      aria-label={tr("Cerrar (sigue en la bandeja)", "Close (keeps running in the tray)")}
      title={tr("Cerrar (sigue en la bandeja)", "Close (keeps running in the tray)")}
      onclick={() => api.windowClose()}
    >
      <Icon name="close" size={16} />
    </button>
  </div>
</header>

<style>
  .titlebar {
    display: flex;
    flex: 0 0 var(--titlebar-h);
    align-items: center;
    gap: var(--space-2);
    height: var(--titlebar-h);
    padding-left: var(--space-3);
    color: var(--text-secondary);
    font-size: 12px;
  }

  .logo {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border-radius: 6px;
    background: color-mix(in srgb, var(--master) 20%, transparent);
    color: var(--master);
  }

  .title {
    flex: 1;
    color: var(--text);
    font-weight: 600;
    letter-spacing: 0.02em;
  }

  .controls {
    display: flex;
    align-self: stretch;
  }

  button {
    display: grid;
    place-items: center;
    width: 46px;
    padding: 0;
    border: none;
    background: transparent;
    cursor: pointer;
    transition: background 120ms;
  }

  /* Fondo del tema; solo el ícono lleva color de Mixer. */
  .minimize {
    color: var(--master);
  }

  .maximize {
    color: var(--meter);
  }

  .close {
    color: var(--danger);
  }

  button:hover {
    background: var(--overlay-2);
  }

  button:active {
    background: var(--overlay-3);
  }

  button:focus-visible {
    outline: 2px solid currentColor;
    outline-offset: -2px;
  }
</style>
