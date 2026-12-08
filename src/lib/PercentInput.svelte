<script lang="ts">
  // Porcentaje grande sobre el slider. Clic = escribir el valor exacto:
  // Enter confirma, Esc (o salir del campo) cancela.
  import { tr } from "./i18n.svelte";
  import { tick } from "svelte";

  let {
    value,
    label,
    onchange,
  }: { value: number; label: string; onchange: (value: number) => void } = $props();

  let editing = $state(false);
  let text = $state("");
  let input: HTMLInputElement | undefined = $state();

  const percent = $derived(Math.round(value * 100));

  async function start(): Promise<void> {
    text = String(percent);
    editing = true;
    await tick();
    input?.focus();
    input?.select();
  }

  function confirm(): void {
    const parsed = Number.parseInt(text.replace("%", "").trim(), 10);
    editing = false;
    if (Number.isFinite(parsed)) {
      onchange(Math.min(100, Math.max(0, parsed)) / 100);
    }
  }

  function onkeydown(e: KeyboardEvent): void {
    if (e.key === "Enter") {
      e.preventDefault();
      confirm();
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      editing = false;
    }
  }
</script>

{#if editing}
  <input
    bind:this={input}
    bind:value={text}
    class="value"
    type="text"
    inputmode="numeric"
    maxlength="4"
    aria-label="{label} {tr('(0 a 100)', '(0 to 100)')}"
    {onkeydown}
    onblur={() => (editing = false)}
  />
{:else}
  <button
    type="button"
    class="value"
    title={tr("Clic para escribir el valor", "Click to type the value")}
    aria-label={tr(`${label}: ${percent} %. Clic para escribir el valor`, `${label}: ${percent}%. Click to type the value`)}
    onclick={start}
  >
    {percent}%
  </button>
{/if}

<style>
  .value {
    display: block;
    width: 72px;
    height: 32px;
    margin: 0 auto;
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: 20px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    text-align: center;
  }

  button.value {
    cursor: text;
  }

  button.value:hover {
    background: var(--overlay-1);
  }

  button.value:focus-visible,
  input.value {
    border-color: var(--color, var(--master));
    outline: none;
  }

  input.value {
    background: var(--bg-header);
    user-select: text;
  }
</style>
