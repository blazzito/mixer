<script lang="ts">
  // Actualizaciones: Rust busca y avisa por eventos; aquí
  // solo se muestra el resultado y se confirma la instalación. Las notas de
  // la versión se muestran como texto, nunca como HTML.
  import { tr } from "./i18n.svelte";
  import { onMount } from "svelte";
  import { api, events } from "./api";
  import Icon from "./Icon.svelte";
  import { updates } from "./updates.svelte";

  const status = $derived(updates.status);
  let dialog: HTMLDialogElement | undefined = $state();
  let firstButton: HTMLButtonElement | undefined = $state();

  onMount(() => {
    const unlisten = events.onUpdateStatus((next) => updates.receive(next));
    return () => void unlisten.then((stop) => stop());
  });

  // Mientras busca o descarga no se puede cerrar: el resultado llega solo.
  const busy = $derived(status?.state === "checking" || status?.state === "downloading");

  $effect(() => {
    if (!dialog) return;
    if (status && !dialog.open) dialog.showModal();
    else if (!status && dialog.open) dialog.close();
  });

  // Cuando aparecen los botones (resultado listo), el foco va al primero.
  $effect(() => {
    if (status && !busy) firstButton?.focus();
  });

  function close(): void {
    if (!busy) updates.status = null;
  }

  async function install(): Promise<void> {
    updates.status = { state: "downloading", progress: 0 };
    try {
      await api.installUpdate();
    } catch {
      // Rust ya mandó el estado de error (o no había nada pendiente).
      if (updates.status?.state === "downloading") updates.status = { state: "error", action: "install" };
    }
  }
</script>

<dialog
  bind:this={dialog}
  aria-labelledby="update-title"
  aria-describedby="update-text"
  aria-busy={busy}
  oncancel={(e) => {
    e.preventDefault();
    close();
  }}
  onclose={() => {
    // WebView2 puede cerrar con Esc aunque se cancele el evento (sin
    // interacción previa en la página): mientras trabaja, se vuelve a abrir.
    if (busy) dialog?.showModal();
    else updates.status = null;
  }}
>
  {#if status}
    <div class="card" class:error={status.state === "error"}>
      <header>
        <span class="badge">
          <Icon name={status.state === "error" ? "warning" : "download"} size={16} />
        </span>
        <h2 id="update-title">
          {#if status.state === "checking"}
            {tr("Buscando actualizaciones…", "Checking for updates…")}
          {:else if status.state === "upToDate"}
            {tr("Mixer está al día", "Mixer is up to date")}
          {:else if status.state === "available"}
            {tr("Hay una versión nueva", "A new version is available")}
          {:else if status.state === "downloading"}
            {tr("Descargando actualización…", "Downloading update…")}
          {:else}
            {tr("No se pudo actualizar", "Couldn't update")}
          {/if}
        </h2>
      </header>

      <div id="update-text" class="body">
        {#if status.state === "checking"}
          <p>{tr("Consultando la última versión publicada en GitHub.", "Looking up the latest version published on GitHub.")}</p>
          <div class="bar indeterminate"><span></span></div>
        {:else if status.state === "upToDate"}
          <p>{tr(`Tienes la última versión (${status.current}).`, `You have the latest version (${status.current}).`)}</p>
        {:else if status.state === "available"}
          <p>
            {tr(
              `La versión ${status.version} está disponible (tienes la ${status.current}). Mixer se cerrará, se instalará la nueva versión y se volverá a abrir.`,
              `Version ${status.version} is available (you have ${status.current}). Mixer will close, install the new version and open again.`,
            )}
          </p>
          {#if status.notes}
            <pre class="notes">{status.notes}</pre>
          {/if}
        {:else if status.state === "downloading"}
          <p>{tr("Al terminar, Mixer se cerrará para instalarla.", "When it finishes, Mixer will close to install it.")}</p>
          {#if status.progress === null}
            <div class="bar indeterminate" role="progressbar" aria-label={tr("Descarga", "Download")}>
              <span></span>
            </div>
          {:else}
            <div
              class="bar"
              role="progressbar"
              aria-label={tr("Descarga", "Download")}
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={status.progress}
            >
              <span style:width="{status.progress}%"></span>
            </div>
          {/if}
        {:else if status.action === "check"}
          <p>
            {tr(
              "No se pudo consultar si hay versiones nuevas. Revisa tu conexión e inténtalo otra vez.",
              "Couldn't check for new versions. Check your connection and try again.",
            )}
          </p>
        {:else}
          <p>
            {tr(
              "No se pudo descargar o verificar la actualización. Mixer sigue con la versión actual.",
              "Couldn't download or verify the update. Mixer stays on the current version.",
            )}
          </p>
        {/if}
      </div>

      {#if !busy}
        <footer>
          {#if status.state === "available"}
            <button type="button" class="secondary" bind:this={firstButton} onclick={close}>
              {tr("Ahora no", "Not now")}
            </button>
            <button type="button" class="primary" onclick={install}>{tr("Actualizar", "Update")}</button>
          {:else if status.state === "error" && status.action === "install"}
            <button type="button" class="secondary" bind:this={firstButton} onclick={close}>
              {tr("Cerrar", "Close")}
            </button>
            <button type="button" class="primary" onclick={install}>{tr("Reintentar", "Retry")}</button>
          {:else}
            <button type="button" class="secondary" bind:this={firstButton} onclick={close}>
              {tr("Cerrar", "Close")}
            </button>
          {/if}
        </footer>
      {/if}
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
    --tone: var(--master);
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    width: 400px;
    padding: var(--space-4);
    border: 1px solid var(--border);
    border-top: 3px solid var(--tone);
    border-radius: 10px;
    background: var(--bg-column);
    box-shadow: 0 16px 40px var(--shadow-strong);
  }

  .card.error {
    --tone: var(--warning);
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
    background: color-mix(in srgb, var(--tone) 18%, transparent);
    color: var(--tone);
  }

  h2 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
  }

  .body {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  p {
    margin: 0;
    color: var(--text-secondary);
    font-size: 13px;
    line-height: 1.5;
  }

  .notes {
    max-height: 160px;
    margin: 0;
    padding: var(--space-3);
    overflow: auto;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--shadow-soft);
    color: var(--text-secondary);
    font: inherit;
    font-size: 12px;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .bar {
    position: relative;
    height: 6px;
    overflow: hidden;
    border-radius: 3px;
    background: var(--overlay-2);
  }

  .bar span {
    position: absolute;
    inset: 0 auto 0 0;
    border-radius: inherit;
    background: var(--tone);
    transition: width 120ms linear;
  }

  .bar.indeterminate span {
    width: 35%;
    animation: slide 1.1s ease-in-out infinite;
  }

  @keyframes slide {
    from {
      left: -35%;
    }
    to {
      left: 100%;
    }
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
    background: var(--tone);
    color: var(--on-accent);
    font-weight: 600;
  }

  button:focus-visible {
    outline: 2px solid var(--tone);
    outline-offset: 2px;
  }
</style>
