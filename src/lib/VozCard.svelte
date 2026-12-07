<script lang="ts">
  // Tarjeta "Mejorar voz" de la columna Micrófono: interruptor del efecto en
  // el micrófono predeterminado y un resumen. Si no está instalado, el
  // interruptor pide instalarlo (con confirmación: Windows pedirá permiso).
  import type { VozView } from "./api";
  import { mixer } from "./mixer.svelte";

  let { voz, color }: { voz: VozView; color: string } = $props();

  const installing = $derived(mixer.vozInstalling);
  const on = $derived(voz.state === "on");
  const disabled = $derived(installing || voz.state === "unavailable");

  const summary = $derived.by(() => {
    if (installing) return "Instalando…";
    switch (voz.state) {
      case "unavailable":
        return "Falta el instalador";
      case "notInstalled":
        return "Sin instalar";
      case "off":
        return "Apagado";
      case "on":
        return voz.noise > 0 ? `Quita ruido: ${voz.noise} %` : "Encendido";
    }
  });

  const title = $derived.by(() => {
    if (installing) return "Instalando Mejorar voz en este micrófono…";
    switch (voz.state) {
      case "unavailable":
        return "No se encontró el instalador de Mejorar voz junto a Mixer";
      case "notInstalled":
        return "Instalar Mejorar voz en este micrófono: quita ruido de fondo y graves molestos";
      case "off":
        return "Encender Mejorar voz";
      case "on":
        return "Apagar Mejorar voz";
    }
  });
</script>

<label class="voz" class:on class:disabled style:--color={color} {title}>
  <input
    type="checkbox"
    role="switch"
    checked={on}
    {disabled}
    aria-label="Mejorar voz"
    onchange={(e) => {
      // El estado lo manda Rust: la casilla no cambia sola.
      e.currentTarget.checked = on;
      mixer.toggleVoz();
    }}
  />
  <span class="text">
    <span class="name">Mejorar voz</span>
    <span class="summary" aria-live="polite">{summary}</span>
  </span>
</label>

<style>
  .voz {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-top: var(--space-2);
    padding: 6px var(--space-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    cursor: pointer;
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
    cursor: default;
    opacity: 0.6;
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
