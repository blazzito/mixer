<script lang="ts">
  // Confirmación de "Restablecer audio de Windows" (se pide desde la bandeja).
  import { tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import { mixer } from "./mixer.svelte";

  let dialog: HTMLDialogElement | undefined = $state();
  let cancelButton: HTMLButtonElement | undefined = $state();

  // El foco empieza en "Cancelar": restablecer no se hace por accidente.
  $effect(() => {
    if (!dialog || dialog.open) return;
    dialog.showModal();
    cancelButton?.focus();
  });

  function cancel(): void {
    dialog?.close();
    mixer.confirmingReset = false;
  }

  function confirm(): void {
    dialog?.close();
    void mixer.resetAudio();
  }
</script>

<dialog
  bind:this={dialog}
  aria-labelledby="reset-title"
  aria-describedby="reset-text"
  oncancel={(e) => {
    e.preventDefault();
    cancel();
  }}
>
  <div class="card">
    <header>
      <span class="badge"><Icon name="warning" size={16} /></span>
      <h2 id="reset-title">{tr("Restablecer audio de Windows", "Reset Windows audio")}</h2>
    </header>
    <p id="reset-text">
      {tr(
        'Todas las apps volverán a sonar por el dispositivo predeterminado de Windows y al 100 %, y quedarán en "Sin asignar". Tus canales se conservan.',
        'Every app will play on the Windows default device again at 100%, and move to "Unassigned". Your channels are kept.',
      )}
    </p>
    <footer>
      <button type="button" class="secondary" bind:this={cancelButton} onclick={cancel}>
        {tr("Cancelar", "Cancel")}
      </button>
      <button type="button" class="primary" onclick={confirm}>{tr("Restablecer", "Reset")}</button>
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
    width: 380px;
    padding: var(--space-4);
    border: 1px solid var(--border);
    border-top: 3px solid var(--warning);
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
    background: color-mix(in srgb, var(--warning) 18%, transparent);
    color: var(--warning);
  }

  h2 {
    margin: 0;
    font-size: 14px;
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
    background: var(--warning);
    color: var(--on-accent);
    font-weight: 600;
  }

  button:focus-visible {
    outline: 2px solid var(--warning);
    outline-offset: 2px;
  }
</style>
