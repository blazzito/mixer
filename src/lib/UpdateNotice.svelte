<script lang="ts">
  // Aviso de que hay una versión nueva de Mixer (encontrada al abrirlo).
  import { tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import { updates } from "./updates.svelte";
</script>

{#if updates.found}
  <div class="notice" role="status">
    <Icon name="download" size={16} />
    <div class="text">
      <span>
        {tr(`Hay una versión nueva de Mixer: ${updates.found.version}.`, `There's a new version of Mixer: ${updates.found.version}.`)}
      </span>
      <span class="hint">
        {tr(`Tienes la ${updates.found.current}. Verás las novedades antes de instalarla.`, `You have ${updates.found.current}. You'll see what's new before installing it.`)}
      </span>
    </div>
    <button type="button" class="update" onclick={() => updates.open()}>{tr("Actualizar…", "Update…")}</button>
    <button
      type="button"
      class="close"
      title={tr("Ahora no (volverá a avisar al abrir Mixer)", "Not now (you'll be told again when Mixer opens)")}
      aria-label={tr("Ahora no", "Not now")}
      onclick={() => (updates.found = null)}
    >
      <Icon name="close" size={14} />
    </button>
  </div>
{/if}

<style>
  .notice {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    border: 1px solid color-mix(in srgb, var(--master) 35%, transparent);
    border-radius: var(--radius-control);
    background: color-mix(in srgb, var(--master) 10%, var(--bg-window));
    color: var(--text);
    font-size: 12.5px;
    line-height: 1.45;
  }

  .text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .hint {
    color: var(--text-secondary);
    font-size: 12px;
  }

  button {
    border: none;
    border-radius: var(--radius-control);
    font: inherit;
    cursor: pointer;
  }

  button:focus-visible {
    outline: 2px solid var(--master);
    outline-offset: 2px;
  }

  .update {
    flex-shrink: 0;
    height: 30px;
    padding: 0 var(--space-3);
    background: var(--master);
    color: var(--on-accent);
    font-weight: 600;
  }

  .close {
    display: grid;
    flex-shrink: 0;
    place-items: center;
    width: 26px;
    height: 26px;
    background: transparent;
    color: var(--text-secondary);
  }

  .close:hover {
    background: var(--overlay-2);
    color: var(--text);
  }
</style>
