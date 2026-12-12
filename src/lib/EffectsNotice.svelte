<script lang="ts">
  // Aviso de que los efectos necesitan un arreglo: Windows quitó alguno, un
  // dispositivo volvió con otro código o Mixer trae una versión más nueva.
  // Un solo botón lo arregla todo (Windows pide permiso una vez). Sale arriba
  // del mezclador y, aunque se descarte, en Configuración > Dispositivos.
  import { shortDeviceName } from "./devices";
  import { tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import { mixer } from "./mixer.svelte";

  let { dismissable = false }: { dismissable?: boolean } = $props();

  const health = $derived(mixer.effects);
  const visible = $derived(
    dismissable
      ? mixer.effectsNotice
      : health !== null && (health.outdated || health.lost.length > 0),
  );

  const feature = (f: "voice" | "sound"): string =>
    f === "voice" ? tr("Mejorar voz", "Enhance voice") : tr("Mejorar sonido", "Enhance sound");
</script>

{#if visible && health}
  <div class="notice" role="status">
    <Icon name="warning" size={16} />
    <div class="text">
      {#each health.lost as lost (lost.feature + lost.id)}
        <span>
          {#if lost.reason === "moved"}
            {tr(
              `Windows volvió a registrar ${shortDeviceName(lost.name)} y se quedó sin ${feature(lost.feature)}.`,
              `Windows registered ${shortDeviceName(lost.name)} again and it lost ${feature(lost.feature)}.`,
            )}
          {:else}
            {tr(
              `Windows quitó ${feature(lost.feature)} de ${shortDeviceName(lost.name)}.`,
              `Windows removed ${feature(lost.feature)} from ${shortDeviceName(lost.name)}.`,
            )}
          {/if}
        </span>
      {/each}
      {#if health.outdated}
        <span>
          {tr(
            "Hay una versión nueva de Mejorar voz y Mejorar sonido.",
            "There's a new version of Enhance voice and Enhance sound.",
          )}
        </span>
      {/if}
      <span class="hint">
        {health.lost.length > 0
          ? tr(
              "Se puede volver a poner con los mismos ajustes. Windows pedirá permiso y el audio se reiniciará unos segundos.",
              "It can be put back with the same settings. Windows will ask for permission and the audio will restart for a few seconds.",
            )
          : tr(
              "Tus ajustes no cambian. Windows pedirá permiso y el audio se reiniciará unos segundos.",
              "Your settings don't change. Windows will ask for permission and the audio will restart for a few seconds.",
            )}
      </span>
    </div>
    <button type="button" class="fix" disabled={mixer.effectsFixing} onclick={() => mixer.fixEffects()}>
      {mixer.effectsFixing
        ? tr("Un momento…", "One moment…")
        : health.lost.length > 0
          ? tr("Reparar", "Repair")
          : tr("Actualizar", "Update")}
    </button>
    {#if dismissable}
      <button
        type="button"
        class="close"
        disabled={mixer.effectsFixing}
        title={tr("Ahora no (sigue en Configuración > Dispositivos)", "Not now (it stays in Settings > Devices)")}
        aria-label={tr("Ahora no", "Not now")}
        onclick={() => mixer.dismissEffects()}
      >
        <Icon name="close" size={14} />
      </button>
    {/if}
  </div>
{/if}

<style>
  .notice {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    border: 1px solid color-mix(in srgb, var(--warning) 35%, transparent);
    border-radius: var(--radius-control);
    background: color-mix(in srgb, var(--warning) 10%, var(--bg-window));
    color: var(--warning-text);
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

  button:disabled {
    opacity: 0.6;
    cursor: default;
  }

  button:focus-visible {
    outline: 2px solid var(--warning);
    outline-offset: 2px;
  }

  .fix {
    flex-shrink: 0;
    height: 30px;
    padding: 0 var(--space-4);
    background: var(--warning);
    color: var(--on-accent);
    font-weight: 600;
  }

  .close {
    display: grid;
    flex-shrink: 0;
    place-items: center;
    width: 26px;
    height: 26px;
    padding: 0;
    background: transparent;
    color: inherit;
  }

  .close:hover:not(:disabled) {
    background: var(--overlay-2);
  }
</style>
