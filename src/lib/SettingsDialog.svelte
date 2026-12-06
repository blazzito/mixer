<script lang="ts">
  // Configuración: tema, inicio con Windows, actualizaciones y restablecer.
  // Se abre con el engranaje de la ventana o con "Configuración…" en la bandeja.
  // Cada cambio se aplica al momento (Rust lo guarda y sincroniza la bandeja).
  import { onMount } from "svelte";
  import { api, type Theme } from "./api";
  import Icon from "./Icon.svelte";
  import { mixer } from "./mixer.svelte";

  let dialog: HTMLDialogElement | undefined = $state();
  let closeButton: HTMLButtonElement | undefined = $state();
  let version = $state<string | null>(null);

  const settings = $derived(mixer.data?.settings);

  const THEMES: { value: Theme; label: string }[] = [
    { value: "dark", label: "Oscuro" },
    { value: "light", label: "Claro" },
  ];

  onMount(() => {
    api.appVersion().then(
      (v) => (version = v),
      () => (version = null),
    );
  });

  $effect(() => {
    if (!dialog || dialog.open) return;
    dialog.showModal();
    closeButton?.focus();
  });

  function close(): void {
    dialog?.close();
    mixer.settingsOpen = false;
  }

  function checkUpdates(): void {
    close();
    api.checkUpdates().catch(() => {});
  }

  function resetAudio(): void {
    close();
    mixer.confirmingReset = true;
  }
</script>

<dialog
  bind:this={dialog}
  aria-labelledby="settings-title"
  oncancel={(e) => {
    e.preventDefault();
    close();
  }}
  onclose={() => (mixer.settingsOpen = false)}
>
  {#if settings}
    <div class="card">
      <header>
        <span class="badge"><Icon name="gear" size={16} /></span>
        <h2 id="settings-title">Configuración</h2>
        <button
          type="button"
          class="icon-button"
          aria-label="Cerrar configuración"
          bind:this={closeButton}
          onclick={close}
        >
          <Icon name="close" size={16} />
        </button>
      </header>

      <section aria-labelledby="settings-look">
        <h3 id="settings-look">Apariencia</h3>
        <div class="row">
          <span class="label" id="theme-label">Tema</span>
          <div class="segmented" role="radiogroup" aria-labelledby="theme-label">
            {#each THEMES as theme (theme.value)}
              <!-- Radios reales: flechas del teclado y lectores de pantalla. -->
              <label class:checked={settings.theme === theme.value}>
                <input
                  type="radio"
                  name="theme"
                  value={theme.value}
                  checked={settings.theme === theme.value}
                  onchange={() => mixer.updateSettings({ theme: theme.value })}
                />
                {theme.label}
              </label>
            {/each}
          </div>
        </div>
      </section>

      <section aria-labelledby="settings-start">
        <h3 id="settings-start">Inicio</h3>
        <label class="row">
          <span class="text">
            <span class="label">Iniciar con Windows</span>
            <span class="hint">Mixer se abre solo al iniciar sesión.</span>
          </span>
          <input
            type="checkbox"
            role="switch"
            checked={settings.startWithWindows}
            onchange={(e) => mixer.updateSettings({ startWithWindows: e.currentTarget.checked })}
          />
        </label>
        <label class="row" class:disabled={!settings.startWithWindows}>
          <span class="text">
            <span class="label">Iniciar minimizado</span>
            <span class="hint">Al iniciar con Windows, queda solo en la bandeja.</span>
          </span>
          <input
            type="checkbox"
            role="switch"
            disabled={!settings.startWithWindows}
            checked={settings.startMinimized}
            onchange={(e) => mixer.updateSettings({ startMinimized: e.currentTarget.checked })}
          />
        </label>
      </section>

      <section aria-labelledby="settings-updates">
        <h3 id="settings-updates">Actualizaciones</h3>
        <div class="row">
          <span class="text">
            <span class="label">Versión {version ?? "—"}</span>
            <span class="hint">Solo se conecta a internet cuando lo pides.</span>
          </span>
          <button type="button" class="secondary" onclick={checkUpdates}>
            Buscar actualizaciones
          </button>
        </div>
      </section>

      <section aria-labelledby="settings-audio">
        <h3 id="settings-audio">Audio</h3>
        <div class="row">
          <span class="text">
            <span class="label">Restablecer audio de Windows</span>
            <span class="hint">Todas las apps al predeterminado y al 100 %.</span>
          </span>
          <button type="button" class="secondary" onclick={resetAudio}>Restablecer…</button>
        </div>
      </section>
    </div>
  {/if}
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
    border-top: 3px solid var(--master);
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
    background: color-mix(in srgb, var(--master) 18%, transparent);
    color: var(--master);
  }

  h2 {
    flex: 1;
    margin: 0;
    font-size: 14px;
    font-weight: 600;
  }

  h3 {
    margin: 0 0 var(--space-1);
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }

  section {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding-top: var(--space-3);
    border-top: 1px solid var(--border);
  }

  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    min-height: 36px;
  }

  label.row {
    cursor: pointer;
  }

  .row.disabled {
    opacity: 0.5;
    cursor: default;
  }

  .text {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .label {
    font-size: 13px;
  }

  .hint {
    color: var(--text-secondary);
    font-size: 12px;
  }

  button {
    font: inherit;
    cursor: pointer;
  }

  .icon-button {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    padding: 0;
    border: none;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text-secondary);
  }

  .icon-button:hover {
    background: var(--overlay-2);
    color: var(--text);
  }

  .secondary {
    flex-shrink: 0;
    height: 32px;
    padding: 0 var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text);
    font-size: 13px;
  }

  .secondary:hover {
    border-color: var(--border-hover);
  }

  /* Tema: dos botones pegados, el elegido resaltado. */
  .segmented {
    display: flex;
    padding: 2px;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--overlay-1);
  }

  .segmented label {
    position: relative;
    display: grid;
    place-items: center;
    min-width: 76px;
    height: 28px;
    padding: 0 var(--space-3);
    border-radius: 4px;
    color: var(--text-secondary);
    font-size: 13px;
    cursor: pointer;
  }

  .segmented input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }

  .segmented label:has(input:focus-visible) {
    outline: 2px solid var(--master);
    outline-offset: 1px;
  }

  .segmented label.checked {
    background: var(--bg-column);
    color: var(--text);
    font-weight: 600;
    box-shadow: 0 1px 3px var(--shadow-soft);
  }

  /* Interruptor. */
  input[role="switch"] {
    appearance: none;
    position: relative;
    flex-shrink: 0;
    width: 38px;
    height: 22px;
    margin: 0;
    border-radius: 11px;
    background: var(--muted-fill);
    cursor: inherit;
    transition: background 120ms ease;
  }

  input[role="switch"]::after {
    content: "";
    position: absolute;
    top: 3px;
    left: 3px;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--thumb-top);
    box-shadow: 0 1px 2px var(--shadow-soft);
    transition: transform 120ms ease;
  }

  input[role="switch"]:checked {
    background: var(--master);
  }

  input[role="switch"]:checked::after {
    transform: translateX(16px);
  }

  button:focus-visible,
  input:focus-visible {
    outline: 2px solid var(--master);
    outline-offset: 2px;
  }
</style>
