<script lang="ts">
  // Columna Micrófono: siempre el micrófono predeterminado de Windows (se
  // cambia aquí mismo), "Mejorar voz", su volumen y silencio de Windows,
  // "Escuchar este dispositivo" y las apps que lo están usando.
  import Column from "./Column.svelte";
  import DeviceSelect from "./DeviceSelect.svelte";
  import Icon from "./Icon.svelte";
  import MicAppChip from "./MicAppChip.svelte";
  import { mixer } from "./mixer.svelte";
  import VozCard from "./VozCard.svelte";
  import VozInstallDialog from "./VozInstallDialog.svelte";
  import VozPanel from "./VozPanel.svelte";

  const MIC_COLOR = "#e879f9";

  /** Por qué el nivel solo se ve cuando otra app usa el micrófono. */
  const METER_NOTES = {
    privacy: {
      text: "Windows no deja a Mixer abrir el micrófono: el nivel solo se ve cuando otra app lo usa.",
      title: "Revisa Configuración de Windows > Privacidad y seguridad > Micrófono",
    },
    unavailable: {
      text: "No se pudo abrir el micrófono (quizá otra app lo usa en exclusiva): el nivel solo se ve cuando otra app lo usa.",
      title: "Mixer lo vuelve a intentar cada pocos segundos",
    },
    bluetooth: {
      text: "Micrófono Bluetooth: el nivel solo se ve cuando otra app lo usa.",
      title: "Mixer no lo abre: hacerlo pasaría tus audífonos al modo llamada, con peor sonido",
    },
  } as const;

  const mic = $derived(mixer.data?.mic);
  const present = $derived(mic !== undefined && mic.defaultDeviceId !== null);
  const listenTitle = $derived(
    !mic?.policyAvailable
      ? "Windows no permite cambiar \"Escuchar este dispositivo\" en este equipo"
      : mic.listen
        ? "Dejar de escucharte"
        : "Escucharte por la salida de audio (\"Escuchar este dispositivo\" de Windows)",
  );
</script>

{#if mic && mixer.confirmingVozInstall}
  <VozInstallDialog
    micName={mic.devices.find((d) => d.id === mic.defaultDeviceId)?.name ?? "este micrófono"}
  />
{/if}

{#if mic && mixer.vozPanelOpen}
  <VozPanel
    micName={mic.devices.find((d) => d.id === mic.defaultDeviceId)?.name ?? "Micrófono"}
  />
{/if}

{#if mic}
  <Column
    title="Micrófono"
    icon="mic"
    color={MIC_COLOR}
    volume={mic.volume ?? 0}
    muted={mic.muted}
    level={mixer.levels.mic}
    zone=":microfono"
    zoneTitle="Lo están usando"
    apps={[]}
    icons={{ on: "mic", off: "micOff" }}
    inactive={!present || mic.volume === null}
    onvolume={(v) => mixer.setMicVolume(v)}
    onmute={() => mixer.toggleMicMute()}
  >
    {#snippet device()}
      <DeviceSelect />
      {#if present && mic.voz}
        <VozCard voz={mic.voz} color={MIC_COLOR} />
      {/if}
    {/snippet}
    {#snippet controls()}
      <button
        type="button"
        class="listen"
        class:on={mic.listen}
        disabled={!present || !mic.policyAvailable}
        aria-pressed={mic.listen}
        aria-label={mic.listen ? "Dejar de escuchar el micrófono" : "Escuchar el micrófono"}
        title={listenTitle}
        onclick={() => mixer.toggleMicListen()}
      >
        <Icon name="headphones" size={18} />
      </button>
    {/snippet}
    {#snippet zoneBody()}
      {#each mic.apps as app (app.exe)}
        <MicAppChip {app} color={MIC_COLOR} />
      {:else}
        <p class="empty">
          {present ? "Ninguna app está usando el micrófono" : "No hay ningún micrófono conectado"}
        </p>
      {/each}
      {#if present && mic.meterNote}
        {@const note = METER_NOTES[mic.meterNote]}
        <p class="note" title={note.title}>{note.text}</p>
      {/if}
    {/snippet}
  </Column>
{/if}

<style>
  .listen {
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
  }

  .listen:hover:not(:disabled) {
    color: var(--text);
    border-color: var(--border-hover);
  }

  .listen:focus-visible {
    outline: 2px solid var(--color);
    outline-offset: 1px;
  }

  .listen:disabled {
    cursor: default;
    opacity: 0.5;
  }

  /* Escuchándose: con el color de la columna. */
  .listen.on {
    border-color: color-mix(in srgb, var(--color) 75%, transparent);
    background: color-mix(in srgb, var(--color) 18%, transparent);
    color: color-mix(in srgb, var(--color) var(--accent-text-mix), #000);
  }

  .empty,
  .note {
    margin: 0;
    font-size: 12px;
  }

  .empty {
    color: var(--text-faint);
  }

  .note {
    color: var(--warning-text);
  }
</style>
