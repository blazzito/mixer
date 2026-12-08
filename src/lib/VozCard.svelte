<script lang="ts">
  // Tarjeta "Mejorar voz" de la columna Micrófono: interruptor del efecto en
  // el micrófono predeterminado y una etiqueta por cada mejora encendida. Si
  // no está instalado, el
  // interruptor pide instalarlo (con confirmación: Windows pedirá permiso).
  import { tr } from "./i18n.svelte";
  import type { VozView } from "./api";
  import Icon from "./Icon.svelte";
  import { mixer } from "./mixer.svelte";
  import { vozBadges } from "./vozsummary";

  let { voz, color }: { voz: VozView; color: string } = $props();

  const installing = $derived(mixer.vozInstalling);
  const on = $derived(voz.state === "on");
  const disabled = $derived(installing || voz.state === "unavailable");
  const badges = $derived(on && voz.settings && !installing ? vozBadges(voz.settings, mixer.data?.vozPresets) : []);

  const summary = $derived.by(() => {
    if (installing) return tr("Instalando…", "Installing…");
    switch (voz.state) {
      case "unavailable":
        return tr("Falta el instalador", "Installer missing");
      case "notInstalled":
        return tr("Sin instalar", "Not installed");
      case "off":
        return tr("Apagado", "Off");
      case "on":
        return badges.length ? "" : tr("Sin mejoras activas", "No enhancements on");
    }
  });

  const title = $derived.by(() => {
    if (installing) return tr("Instalando Mejorar voz en este micrófono…", "Installing Enhance voice on this microphone…");
    switch (voz.state) {
      case "unavailable":
        return tr("No se encontró el instalador de Mejorar voz junto a Mixer", "Enhance voice's installer wasn't found next to Mixer");
      case "notInstalled":
        return tr(
          "Instalar Mejorar voz en este micrófono: quita ruido de fondo y graves molestos",
          "Install Enhance voice on this microphone: removes background noise and annoying rumble",
        );
      case "off":
        return tr("Encender Mejorar voz", "Turn on Enhance voice");
      case "on":
        return tr("Apagar Mejorar voz", "Turn off Enhance voice");
    }
  });
</script>

<div class="voz" class:on class:disabled style:--color={color}>
<div class="top">
<label class="main" {title}>
  <input
    type="checkbox"
    role="switch"
    checked={on}
    {disabled}
    aria-label={tr("Mejorar voz", "Enhance voice")}
    onchange={(e) => {
      // El estado lo manda Rust: la casilla no cambia sola.
      e.currentTarget.checked = on;
      mixer.toggleVoz();
    }}
  />
  <span class="text">
    <span class="name">{tr("Mejorar voz", "Enhance voice")}</span>
    {#if summary}<span class="summary" aria-live="polite">{summary}</span>{/if}
  </span>
</label>
{#if voz.state === "on" || voz.state === "off"}
  <button
    type="button"
    class="gear"
    aria-label={tr("Ajustes de Mejorar voz", "Enhance voice settings")}
    title={tr("Ajustes de Mejorar voz", "Enhance voice settings")}
    disabled={installing}
    onclick={() => (mixer.vozPanelOpen = true)}
  >
    <Icon name="gear" size={15} />
  </button>
{/if}
</div>
{#if badges.length}
  <ul class="badges" aria-label={tr("Mejoras encendidas", "Enhancements on")}>
    {#each badges as b (b.text)}
      <li title={b.title}>{b.text}</li>
    {/each}
  </ul>
{/if}
</div>

<style>
  .voz {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-top: var(--space-2);
    padding: 6px var(--space-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    transition:
      border-color 120ms ease,
      background 120ms ease;
  }

  .voz:hover:not(.disabled) {
    border-color: var(--border-hover);
  }

  .voz.on {
    border-color: color-mix(in srgb, var(--meter) 45%, transparent);
    background: color-mix(in srgb, var(--meter) 8%, transparent);
  }

  .voz.disabled {
    opacity: 0.6;
  }

  .voz {
    flex-direction: column;
    align-items: stretch;
  }

  .top {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .badges {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .badges li {
    padding: 1px 7px;
    border: 1px solid color-mix(in srgb, var(--meter) 35%, transparent);
    border-radius: var(--radius-pill);
    background: color-mix(in srgb, var(--meter) 10%, transparent);
    color: color-mix(in srgb, var(--meter) var(--accent-text-mix), #000);
    font-size: 10.5px;
    line-height: 1.5;
    white-space: nowrap;
  }

  .main {
    flex: 1;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
    cursor: pointer;
  }

  .disabled .main {
    cursor: default;
  }

  .gear {
    display: grid;
    flex-shrink: 0;
    place-items: center;
    width: 26px;
    height: 26px;
    padding: 0;
    border: none;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
  }

  .gear:hover:not(:disabled) {
    background: var(--overlay-1);
    color: var(--text);
  }

  .gear:focus-visible {
    outline: 2px solid var(--color);
    outline-offset: 2px;
  }

  .text {
    display: flex;
    flex-direction: column;
    min-width: 0;
    line-height: 1.25;
  }

  .name {
    font-size: 12px;
    font-weight: 600;
  }

  .summary {
    overflow: hidden;
    color: var(--text-secondary);
    font-size: 11px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .on .summary {
    color: color-mix(in srgb, var(--meter) var(--accent-text-mix), #000);
  }

  /* Interruptor (como en Configuración). */
  input[role="switch"] {
    appearance: none;
    position: relative;
    flex-shrink: 0;
    width: 34px;
    height: 20px;
    margin: 0;
    border-radius: 10px;
    background: var(--muted-fill);
    cursor: inherit;
    transition: background 120ms ease;
  }

  input[role="switch"]::after {
    content: "";
    position: absolute;
    top: 3px;
    left: 3px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--thumb-top);
    box-shadow: 0 1px 2px var(--shadow-soft);
    transition: transform 120ms ease;
  }

  input[role="switch"]:checked {
    background: var(--meter);
  }

  input[role="switch"]:checked::after {
    transform: translateX(14px);
  }

  input:focus-visible {
    outline: 2px solid var(--color);
    outline-offset: 2px;
  }
</style>
