<script lang="ts">
  // "Novedades de Mixer X": se muestra una vez al abrir la versión recién
  // instalada, con las notas del release (guardadas antes de instalar).
  // Las notas se muestran como texto, nunca como HTML.
  import { tr } from "./i18n.svelte";
  import type { UpdateNotes } from "./api";
  import Icon from "./Icon.svelte";
  import { mixer } from "./mixer.svelte";

  let { notes }: { notes: UpdateNotes } = $props();

  let dialog: HTMLDialogElement | undefined = $state();
  let okButton: HTMLButtonElement | undefined = $state();

  $effect(() => {
    if (!dialog || dialog.open) return;
    dialog.showModal();
    okButton?.focus();
  });

  function close(): void {
    dialog?.close();
    mixer.dismissUpdateNotes();
  }
</script>

<dialog
  bind:this={dialog}
  aria-labelledby="notes-title"
  oncancel={(e) => {
    e.preventDefault();
    close();
  }}
>
  <div class="card">
    <header>
      <span class="badge"><Icon name="download" size={16} /></span>
      <h2 id="notes-title">{tr("Novedades de Mixer", "What's new in Mixer")} {notes.version}</h2>
    </header>
    {#if notes.notes}
      <pre class="notes">{notes.notes}</pre>
    {:else}
      <p>{tr(`Mixer se actualizó a la versión ${notes.version}.`, `Mixer was updated to version ${notes.version}.`)}</p>
    {/if}
    <footer>
      <button type="button" class="primary" bind:this={okButton} onclick={close}>{tr("Entendido", "Got it")}</button>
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
    width: 440px;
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

  p {
    margin: 0;
    color: var(--text-secondary);
    font-size: 13px;
  }

  .notes {
    max-height: 320px;
    margin: 0;
    padding: var(--space-3);
    overflow: auto;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--overlay-1);
    color: var(--text);
    font: inherit;
    font-size: 13px;
    line-height: 1.55;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
  }

  footer {
    display: flex;
    justify-content: flex-end;
  }

  .primary {
    height: 32px;
    padding: 0 var(--space-4);
    border: none;
    border-radius: var(--radius-control);
    background: var(--meter);
    color: var(--on-accent);
    font: inherit;
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
  }

  .primary:focus-visible {
    outline: 2px solid var(--meter);
    outline-offset: 2px;
  }
</style>
