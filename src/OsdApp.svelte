<script lang="ts">
  // Aviso en pantalla del atajo del micrófono. La ventana es transparente, no
  // toma el foco ni recibe clics; Rust la muestra, la coloca y la oculta.

  import { onMount } from "svelte";
  import { api, events } from "./lib/api";
  import Icon from "./lib/Icon.svelte";

  let muted = $state(true);

  onMount(() => {
    document.documentElement.classList.add("osd");
    let unlisten: (() => void) | undefined;
    void (async () => {
      unlisten = await events.onOsdShow((payload) => {
        muted = payload.muted;
      });
      await api.osdReady().catch(() => {});
    })();
    return () => unlisten?.();
  });
</script>

<div class="osd" class:muted role="status">
  <Icon name={muted ? "micOff" : "mic"} size={20} />
  <span>{muted ? "Micrófono silenciado" : "Micrófono activo"}</span>
</div>

<style>
  :global(html.osd),
  :global(html.osd body) {
    background: transparent;
  }

  .osd {
    box-sizing: border-box;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    width: 100vw;
    height: 100vh;
    border: 1px solid rgb(45 212 168 / 0.55);
    border-radius: 999px;
    background: rgb(20 24 29 / 0.92);
    color: #7cf0cf;
    font-family: "Segoe UI Variable", "Segoe UI", sans-serif;
    font-size: 14px;
    font-weight: 600;
  }

  .osd.muted {
    border-color: rgb(240 82 82 / 0.6);
    color: #ff8a8a;
  }
</style>
