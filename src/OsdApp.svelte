<script lang="ts">
  // Avisos en pantalla: el del atajo del micrófono, el del volumen del canal
  // que mueve el dial y el de un dispositivo que se conecta o desconecta. La ventana es transparente, no toma el foco ni recibe
  // clics; Rust la muestra, la coloca, le da el tamaño y la oculta.

  import { onMount } from "svelte";
  import { api, events, type OsdNotice } from "./lib/api";
  import { deviceKindIcon, shortDeviceName } from "./lib/devices";
  import Icon from "./lib/Icon.svelte";
  import { setLanguage, tr } from "./lib/i18n.svelte";

  let notice = $state<OsdNotice>({ kind: "mic", muted: true });

  onMount(() => {
    document.documentElement.classList.add("osd");
    let unlisten: (() => void) | undefined;
    void (async () => {
      unlisten = await events.onOsdShow((next) => {
        setLanguage(next.lang);
        notice = next;
      });
      await api.osdReady().catch(() => {});
    })();
    return () => unlisten?.();
  });
</script>

{#if notice.kind === "mic"}
  <div class="pill" class:muted={notice.muted} role="status">
    <Icon name={notice.muted ? "micOff" : "mic"} size={20} />
    <span>
      {notice.muted
        ? tr("Micrófono silenciado", "Microphone muted")
        : tr("Micrófono activo", "Microphone on")}
    </span>
  </div>
{:else if notice.kind === "device"}
  <div class="device" class:light={notice.light} class:gone={!notice.connected} role="status">
    <Icon name={deviceKindIcon(notice.device)} size={24} />
    <div class="lines">
      <span class="title">
        {shortDeviceName(notice.name)}{#if notice.more > 0}{tr(
            ` y ${notice.more} más`,
            ` and ${notice.more} more`,
          )}{/if}
      </span>
      <span class="state">
        {notice.connected ? tr("Conectado", "Connected") : tr("Desconectado", "Disconnected")}
      </span>
      {#if notice.sound}
        <span class="detail">
          {tr("Sonido:", "Sound:")}
          <b>{notice.sound.map(shortDeviceName).join(", ") || tr("no queda ninguna salida", "no outputs left")}</b>
        </span>
      {/if}
      {#if notice.mic}
        <span class="detail">
          {tr("Micrófono:", "Microphone:")}
          <b>{notice.mic.map(shortDeviceName).join(", ") || tr("no queda ninguno", "none left")}</b>
        </span>
      {/if}
    </div>
  </div>
{:else}
  <div
    class="card"
    class:light={notice.light}
    class:muted={notice.muted}
    style:--color={notice.color}
    role="status"
  >
    {#if notice.muted}
      <span class="value">{tr("Silenciado", "Muted")}</span>
    {:else}
      <span class="value">{Math.round(notice.volume * 100)}<small>%</small></span>
    {/if}
    <span class="name">{notice.name}</span>
  </div>
{/if}

<style>
  :global(html.osd),
  :global(html.osd body) {
    background: transparent;
  }

  .pill,
  .card,
  .device {
    box-sizing: border-box;
    width: 100vw;
    height: 100vh;
    font-family: "Segoe UI Variable", "Segoe UI", sans-serif;
  }

  /* Micrófono: píldora verde (activo) o roja (silenciado). */
  .pill {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    border: 1px solid rgb(45 212 168 / 0.55);
    border-radius: 999px;
    background: rgb(20 24 29 / 0.92);
    color: #7cf0cf;
    font-size: 14px;
    font-weight: 600;
  }

  .pill.muted {
    border-color: rgb(240 82 82 / 0.6);
    color: #ff8a8a;
  }

  /* Dispositivo: verde si se conecta, ámbar si se va. */
  .device {
    --tone: #7cf0cf;

    display: flex;
    align-items: center;
    gap: 14px;
    padding: 0 18px;
    border: 1px solid color-mix(in srgb, var(--tone) 55%, transparent);
    border-radius: 16px;
    background: rgb(20 24 29 / 0.94);
    color: var(--tone);
  }

  .device.gone {
    --tone: #f6c56b;
  }

  .device.light {
    --tone: #0b7a5c;

    background: rgb(255 255 255 / 0.97);
  }

  .device.light.gone {
    --tone: #8a5a00;
  }

  .lines {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .lines > span {
    overflow: hidden;
    font-size: 13px;
    line-height: 20px;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .lines > .title {
    color: #eef1f5;
    font-size: 14px;
    font-weight: 600;
  }

  .state {
    font-weight: 600;
  }

  .detail {
    color: #b8c0cc;
  }

  .detail b {
    color: #eef1f5;
    font-weight: 600;
  }

  .light .title,
  .light .detail b {
    color: #1b1f24;
  }

  .light .detail {
    color: #5b6472;
  }

  /* Volumen: número grande y el canal debajo, con el borde de su color. */
  .card {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 2px;
    overflow: hidden;
    padding: 0 10px;
    border: 1px solid var(--color);
    border-radius: 16px;
    background: rgb(20 24 29 / 0.92);
  }

  .card.light {
    background: rgb(255 255 255 / 0.96);
  }

  .value {
    color: #eef1f5;
    font-size: 40px;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
    line-height: 1.05;
    letter-spacing: -0.01em;
  }

  .value small {
    margin-left: 1px;
    color: #b8c0cc;
    font-size: 22px;
    font-weight: 600;
  }

  .light .value {
    color: #1b1f24;
  }

  .light .value small {
    color: #5b6472;
  }

  .card.muted .value {
    padding: 8px 0 6px;
    color: #ff8a8a;
    font-size: 22px;
  }

  .light.muted .value {
    color: #c62828;
  }

  .name {
    max-width: 100%;
    overflow: hidden;
    color: var(--color);
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
</style>
