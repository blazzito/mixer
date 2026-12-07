<script lang="ts">
  // Deslizador horizontal del panel "Mejorar voz": valor, mínimo, máximo y
  // paso; el texto del valor lo da quien lo usa (con sus unidades).
  let {
    value,
    min,
    max,
    step = 1,
    label,
    valueText,
    disabled = false,
    onchange,
  }: {
    value: number;
    min: number;
    max: number;
    step?: number;
    /** Nombre para lectores de pantalla. */
    label: string;
    /** El valor como se lee ("80 %", "−48 dB"). */
    valueText: string;
    disabled?: boolean;
    onchange: (value: number) => void;
  } = $props();

  const fill = $derived(((value - min) / (max - min)) * 100);
</script>

<input
  type="range"
  {min}
  {max}
  {step}
  {value}
  {disabled}
  aria-label={label}
  aria-valuetext={valueText}
  style:--fill="{fill}%"
  oninput={(e) => onchange(Number(e.currentTarget.value))}
/>

<style>
  input {
    appearance: none;
    width: 100%;
    height: 18px;
    margin: 0;
    background: transparent;
    cursor: pointer;
  }

  input:disabled {
    cursor: default;
    opacity: 0.45;
  }

  input::-webkit-slider-runnable-track {
    height: 4px;
    border-radius: 2px;
    background: linear-gradient(
      to right,
      var(--meter) 0 var(--fill),
      var(--overlay-3) var(--fill) 100%
    );
  }

  input::-webkit-slider-thumb {
    appearance: none;
    width: 14px;
    height: 14px;
    margin-top: -5px;
    border-radius: 50%;
    background: var(--thumb-top);
    box-shadow: 0 1px 3px var(--shadow-soft);
  }

  input:focus-visible {
    outline: 2px solid var(--meter);
    outline-offset: 2px;
    border-radius: 4px;
  }
</style>
