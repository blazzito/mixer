<script lang="ts">
  // "Buscar actualizaciones…" (bandeja): Rust busca y avisa por eventos; aquí
  // solo se muestra el resultado y se confirma la instalación. Las notas de
  // la versión se muestran como texto, nunca como HTML.
  import { onMount } from "svelte";
  import { api, events, type UpdateStatus } from "./api";
  import Icon from "./Icon.svelte";

  let status = $state<UpdateStatus | null>(null);
  let dialog: HTMLDialogElement | undefined = $state();
  let firstButton: HTMLButtonElement | undefined = $state();

  onMount(() => {
    const unlisten = events.onUpdateStatus((next) => (status = next));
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
    if (!busy) status = null;
  }

  async function install(): Promise<void> {
    status = { state: "downloading", progress: 0 };
    try {
      await api.installUpdate();
    } catch {
      // Rust ya mandó el estado de error (o no había nada pendiente).
      if (status?.state === "downloading") status = { state: "error", action: "install" };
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
    else status = null;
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
            Buscando actualizaciones…
          {:else if status.state === "upToDate"}
            Mixer está al día
          {:else if status.state === "available"}
            Hay una versión nueva
          {:else if status.state === "downloading"}
            Descargando actualización…
          {:else}
            No se pudo actualizar
          {/if}
        </h2>
      </header>

      <div id="update-text" class="body">
        {#if status.state === "checking"}
          <p>Consultando la última versión publicada en GitHub.</p>
          <div class="bar indeterminate"><span></span></div>
        {:else if status.state === "upToDate"}
          <p>Tienes la última versión ({status.current}).</p>
        {:else if status.state === "available"}
          <p>
            La versión {status.version} está disponible (tienes la {status.current}). Mixer se
            cerrará, se instalará la nueva versión y se volverá a abrir.
          </p>
          {#if status.notes}
            <pre class="notes">{status.notes}</pre>
          {/if}
        {:else if status.state === "downloading"}
          <p>Al terminar, Mixer se cerrará para instalarla.</p>
          {#if status.progress === null}
            <div class="bar indeterminate" role="progressbar" aria-label="Descarga">
              <span></span>
            </div>
          {:else}
            <div
              class="bar"
              role="progressbar"
              aria-label="Descarga"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={status.progress}
            >
              <span style:width="{status.progress}%"></span>
            </div>
          {/if}
        {:else if status.action === "check"}
          <p>No se pudo consultar si hay versiones nuevas. Revisa tu conexión e inténtalo otra vez.</p>
        {:else}
          <p>
            No se pudo descargar o verificar la actualización. Mixer sigue con la versión actual.
          </p>
        {/if}
      </div>

      {#if !busy}
        <footer>
          {#if status.state === "available"}
            <button type="button" class="secondary" bind:this={firstButton} onclick={close}>
              Ahora no
            </button>
            <button type="button" class="primary" onclick={install}>Actualizar</button>
          {:else if status.state === "error" && status.action === "install"}
            <button type="button" class="secondary" bind:this={firstButton} onclick={close}>
              Cerrar
            </button>
            <button type="button" class="primary" onclick={install}>Reintentar</button>
          {:else}
            <button type="button" class="secondary" bind:this={firstButton} onclick={close}>
              Cerrar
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
    background: rgb(10 12 15 / 0.6);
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
    box-shadow: 0 16px 40px rgb(0 0 0 / 0.5);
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
    background: rgb(0 0 0 / 0.2);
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
    background: rgb(255 255 255 / 0.08);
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
