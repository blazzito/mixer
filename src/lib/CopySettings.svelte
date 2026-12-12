<script lang="ts" generics="S extends VozSettings | SoundSettings">
  // "Copiar ajustes de…": trae los ajustes de otro micrófono (Mejorar voz) o
  // de otra salida (Mejorar sonido) que tenga el efecto, también si está
  // desconectado. Después se puede deshacer.
  import { api, type EffectSource, type SoundSettings, type VozSettings } from "./api";
  import { shortDeviceName } from "./devices";
  import { tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";

  let {
    kind,
    deviceId,
    current,
    onapply,
  }: {
    kind: "voice" | "sound";
    deviceId: string;
    /** Los ajustes de ahora (para deshacer). */
    current: () => S | null;
    onapply: (settings: S) => void;
  } = $props();

  let sources = $state<EffectSource<S>[]>([]);
  let before = $state<S | null>(null);
  let trigger: HTMLButtonElement | undefined = $state();
  let menu: HTMLElement | undefined = $state();

  $effect(() => {
    api
      .getEffectSources<S>(kind, deviceId)
      .then((found) => (sources = found))
      .catch(() => (sources = []));
  });

  function toggle(): void {
    if (!menu || !trigger) return;
    menu.togglePopover();
    if (!menu.matches(":popover-open")) return;
    const rect = trigger.getBoundingClientRect();
    menu.style.top = `${rect.bottom + 4}px`;
    menu.style.left = `${Math.max(4, Math.min(rect.left, window.innerWidth - menu.offsetWidth - 4))}px`;
    menu.querySelector("button")?.focus();
  }

  function pick(source: EffectSource<S>): void {
    menu?.hidePopover();
    const now = current();
    if (!now) return;
    before = now;
    // Encendido o apagado se queda como estaba en este dispositivo.
    onapply({ ...source.settings, enabled: now.enabled });
    trigger?.focus();
  }

  function undo(): void {
    if (!before) return;
    onapply({ ...before, enabled: current()?.enabled ?? before.enabled });
    before = null;
  }

  function onkeydown(e: KeyboardEvent): void {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const items = [...(menu?.querySelectorAll("button") ?? [])];
    const at = items.indexOf(document.activeElement as HTMLButtonElement);
    items[(at + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length]?.focus();
  }
</script>

{#if before}
  <button type="button" class="tool" onclick={undo} title={tr("Volver a los ajustes de antes de copiar", "Go back to the settings from before copying")}>
    {tr("Deshacer copia", "Undo copy")}
  </button>
{/if}
<button
  type="button"
  class="tool"
  bind:this={trigger}
  disabled={sources.length === 0}
  aria-haspopup="menu"
  title={sources.length > 0
    ? tr("Usar aquí los ajustes de otro dispositivo", "Use another device's settings here")
    : kind === "voice"
      ? tr("Ningún otro micrófono tiene Mejorar voz", "No other microphone has Enhance voice")
      : tr("Ninguna otra salida tiene Mejorar sonido", "No other output has Enhance sound")}
  onclick={toggle}
>
  {tr("Copiar ajustes de…", "Copy settings from…")}
</button>

<div class="menu" popover="auto" role="menu" tabindex="-1" bind:this={menu} {onkeydown}>
  {#each sources as source (source.id)}
    <button type="button" role="menuitem" title={source.name} onclick={() => pick(source)}>
      <Icon name={kind === "voice" ? "mic" : "headphones"} size={14} />
      <span>{shortDeviceName(source.name)}</span>
    </button>
  {/each}
</div>

<style>
  .tool {
    display: inline-flex;
    align-items: center;
    height: 30px;
    padding: 0 var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: 12.5px;
    white-space: nowrap;
    cursor: pointer;
  }

  .tool:hover:not(:disabled) {
    border-color: var(--border-hover);
  }

  .tool:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .tool:focus-visible {
    outline: 2px solid var(--master);
    outline-offset: 2px;
  }

  .menu {
    position: fixed;
    inset: auto;
    min-width: 180px;
    max-width: 320px;
    margin: 0;
    padding: var(--space-1);
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg-column);
    color: var(--text);
    box-shadow: 0 10px 28px var(--shadow-strong);
  }

  .menu button {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    height: 32px;
    padding: 0 var(--space-2);
    border: none;
    border-radius: 5px;
    background: transparent;
    color: inherit;
    font: inherit;
    font-size: 13px;
    text-align: left;
    cursor: pointer;
  }

  .menu button:hover,
  .menu button:focus-visible {
    background: var(--overlay-2);
    outline: none;
  }

  .menu span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
