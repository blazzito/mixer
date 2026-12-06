<script lang="ts">
  import type { Channel } from "./api";
  import Icon from "./Icon.svelte";
  import { mixer } from "./mixer.svelte";

  let { channel }: { channel: Channel } = $props();

  const DEFAULT = "";
  const MISSING = ":desconectado";

  const devices = $derived(mixer.data?.devices ?? []);
  const disconnected = $derived(mixer.isDisconnected(channel));
  const selected = $derived(
    channel.deviceId === null ? DEFAULT : (mixer.deviceOf(channel)?.id ?? MISSING),
  );
  const disabled = $derived(!mixer.data?.policyAvailable);
  const title = $derived(
    disabled
      ? "Windows no permite cambiar la salida por aplicación en este equipo"
      : disconnected
        ? "El dispositivo de este canal no está conectado: sus apps usan el predeterminado"
        : selected === DEFAULT
          ? `Predeterminado de Windows: ${mixer.defaultDeviceName() ?? "ninguno"}`
          : "Salida del canal",
  );

  function onchange(e: Event & { currentTarget: HTMLSelectElement }): void {
    const value = e.currentTarget.value;
    if (value === MISSING) return;
    mixer.setChannelDevice(channel.id, value === DEFAULT ? null : value);
  }
</script>

<label class="select" class:disconnected {title}>
  <select value={selected} {disabled} {onchange} aria-label="Salida de {channel.name}">
    <option value={DEFAULT}>Predeterminado de Windows</option>
    {#each devices as device (device.id)}
      <option value={device.id}>{device.name}</option>
    {/each}
    {#if disconnected}
      <option value={MISSING} disabled>Desconectado</option>
    {/if}
  </select>
  <span class="arrow"><Icon name="chevron" size={14} /></span>
</label>

<style>
  .select {
    position: relative;
    display: block;
  }

  select {
    width: 100%;
    height: 32px;
    padding: 0 28px 0 10px;
    border: 1px solid #323a44;
    border-radius: 6px;
    background: var(--bg-header);
    color: var(--text);
    font: inherit;
    font-size: 12.5px;
    appearance: none;
    cursor: pointer;
    text-overflow: ellipsis;
  }

  select:hover:not(:disabled) {
    border-color: #46505c;
  }

  select:focus-visible {
    outline: 2px solid var(--master);
    outline-offset: 1px;
  }

  select:disabled {
    color: var(--text-secondary);
    cursor: default;
  }

  option {
    background: var(--bg-column);
    color: var(--text);
  }

  .disconnected select {
    border-color: #b7791f;
    color: #f6c56b;
  }

  .arrow {
    position: absolute;
    right: 9px;
    top: 50%;
    transform: translateY(-50%);
    color: var(--text-secondary);
    pointer-events: none;
  }
</style>
