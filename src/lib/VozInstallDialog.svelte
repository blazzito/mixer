<script lang="ts">
  // Confirmación antes de instalar "Mejorar voz" en el micrófono: Windows
  // pedirá permiso de administrador y el audio se reiniciará unos segundos.
  import Icon from "./Icon.svelte";
  import { mixer } from "./mixer.svelte";

  let { micName }: { micName: string } = $props();

  const enhancements = $derived(mixer.data?.mic.voz?.windowsFx ?? null);

  let dialog: HTMLDialogElement | undefined = $state();
  let cancelButton: HTMLButtonElement | undefined = $state();

  $effect(() => {
    if (!dialog || dialog.open) return;
    dialog.showModal();
    cancelButton?.focus();
  });

  function cancel(): void {
    dialog?.close();
    mixer.confirmingVozInstall = false;
  }

  function confirm(): void {
    dialog?.close();
    void mixer.installVoz();
  }
</script>

<dialog
  bind:this={dialog}
  aria-labelledby="voz-title"
  aria-describedby="voz-text"
  oncancel={(e) => {
    e.preventDefault();
    cancel();
  }}
>
  <div class="card">
    <header>
      <span class="badge"><Icon name="mic" size={16} /></span>
      <h2 id="voz-title">Instalar Mejorar voz</h2>
    </header>
    <div id="voz-text" class="text">
      <p>
        Mejorar voz pone un efecto de audio en <strong>{micName}</strong> que quita ruido de fondo y
        graves molestos. Funciona en todas las apps que usen este micrófono.
      </p>
      <ul>
        <li>Windows te pedirá permiso de administrador, solo para instalarlo.</li>
        <li>El audio de Windows se reiniciará unos segundos.</li>
        <li>Mixer no graba ni guarda tu voz: la procesa al vuelo.</li>
      </ul>
      {#if enhancements === "enhancement"}
        <p class="warn">
          Este micrófono usa una <strong>mejora de audio</strong> de Windows (como Voice Clarity)
          que puede no dejar funcionar a Mejorar voz. Si hace falta, se quitará en este micrófono;
          vuelve sola si quitas Mejorar voz.
        </p>
      {:else if enhancements === "effectsOff"}
        <p class="warn">
          Este micrófono tiene las <strong>Mejoras de audio</strong> de Windows desactivadas, y así
          Mejorar voz no puede funcionar. Si instalas, se activarán en este micrófono; vuelven a
          quedar como estaban si quitas Mejorar voz.
        </p>
      {/if}
    </div>
    <footer>
      <button type="button" class="secondary" bind:this={cancelButton} onclick={cancel}>
        Cancelar
      </button>
      <button type="button" class="primary" onclick={confirm}>Instalar</button>
    </footer>
  </div>
</dialog>

<style>
  dialog {
    padding: 0;
    border: none;
    background: transparent;
    color: var(--text);
  }

  dialog::backdrop {
    background: var(--backdrop);
  }

  .card {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    width: 420px;
    padding: var(--space-4);
    border: 1px solid var(--border);
    border-top: 3px solid var(--meter);
    border-radius: 10px;
    background: var(--bg-column);
    box-shadow: 0 16px 40px var(--shadow-strong);
  }

  header {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .badge {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: var(--radius-control);
    background: color-mix(in srgb, var(--meter) 18%, transparent);
    color: var(--meter);
  }

  h2 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
  }

  .text {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .warn {
    margin: var(--space-3) 0 0;
    padding: var(--space-2) var(--space-3);
    border: 1px solid color-mix(in srgb, var(--warning) 50%, transparent);
    border-radius: var(--radius-control);
    background: color-mix(in srgb, var(--warning) 10%, transparent);
    color: var(--warning-text);
  }

  ul {
    margin: 0;
    padding-left: 18px;
    color: var(--text-secondary);
    font-size: 12px;
    line-height: 1.5;
  }

  strong {
    color: var(--text);
    font-weight: 600;
  }

  p {
    margin: 0;
    color: var(--text-secondary);
    font-size: 13px;
    line-height: 1.5;
  }

  footer {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
  }

  button {
    height: 32px;
    padding: 0 var(--space-4);
    border-radius: var(--radius-control);
    font: inherit;
    font-size: 13px;
    cursor: pointer;
  }

  .secondary {
    border: 1px solid var(--border);
    background: transparent;
    color: var(--text);
  }

  .secondary:hover {
    border-color: var(--border-hover);
  }

  .primary {
    border: none;
    background: var(--meter);
    color: var(--on-accent);
    font-weight: 600;
  }

  button:focus-visible {
    outline: 2px solid var(--warning);
    outline-offset: 2px;
  }
</style>
