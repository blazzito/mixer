<script lang="ts">
  // Columna Micrófono: siempre el micrófono predeterminado de Windows (se
  // cambia aquí mismo), "Mejorar voz", su volumen y silencio de Windows,
  // "Escuchar este dispositivo" y las apps que lo están usando.
  import { tr } from "./i18n.svelte";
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
  function meterNote(kind: "privacy" | "unavailable" | "bluetooth"): { text: string; title: string } {
    switch (kind) {
      case "privacy":
        return {
          text: tr(
            "Windows no deja a Mixer abrir el micrófono: el nivel solo se ve cuando otra app lo usa.",
            "Windows won't let Mixer open the microphone: the level only shows while another app uses it.",
          ),
          title: tr(
            "Revisa Configuración de Windows > Privacidad y seguridad > Micrófono",
            "Check Windows Settings > Privacy & security > Microphone",
          ),
        };
      case "unavailable":
        return {
          text: tr(
            "No se pudo abrir el micrófono (quizá otra app lo usa en exclusiva): el nivel solo se ve cuando otra app lo usa.",
            "Couldn't open the microphone (maybe another app uses it exclusively): the level only shows while another app uses it.",
          ),
          title: tr("Mixer lo vuelve a intentar cada pocos segundos", "Mixer tries again every few seconds"),
        };
      case "bluetooth":
        return {
          text: tr(
            "Micrófono Bluetooth: el nivel solo se ve cuando otra app lo usa.",
            "Bluetooth microphone: the level only shows while another app uses it.",
          ),
          title: tr(
            "Mixer no lo abre: hacerlo pasaría tus audífonos al modo llamada, con peor sonido",
            "Mixer doesn't open it: doing so would switch your headset to call mode, with worse sound",
          ),
        };
    }
  }

  const mic = $derived(mixer.data?.mic);
  const present = $derived(mic !== undefined && mic.defaultDeviceId !== null);
  const listenTitle = $derived(
    !mic?.policyAvailable
      ? tr(
          'Windows no permite cambiar "Escuchar este dispositivo" en este equipo',
          'Windows doesn\'t allow changing "Listen to this device" on this PC',
        )
      : mic.listen
        ? tr("Dejar de escucharte", "Stop listening to yourself")
        : tr(
            'Escucharte por la salida de audio ("Escuchar este dispositivo" de Windows)',
            'Hear yourself through the audio output (Windows "Listen to this device")',
          ),
  );
</script>

{#if mic && mixer.confirmingVozInstall}
  <VozInstallDialog
    micName={mic.devices.find((d) => d.id === mic.defaultDeviceId)?.name ?? tr("este micrófono", "this microphone")}
  />
{/if}

{#if mic && mixer.vozPanelOpen}
  <VozPanel
    micName={mic.devices.find((d) => d.id === mic.defaultDeviceId)?.name ?? tr("Micrófono", "Microphone")}
  />
{/if}

{#if mic}
  <Column
    title={tr("Micrófono", "Microphone")}
    icon="mic"
    color={MIC_COLOR}
    volume={mic.volume ?? 0}
    muted={mic.muted}
    level={mixer.levels.mic}
    zone=":microfono"
    zoneTitle={tr("Lo están usando", "In use by")}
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
        aria-label={mic.listen
          ? tr("Dejar de escuchar el micrófono", "Stop listening to the microphone")
          : tr("Escuchar el micrófono", "Listen to the microphone")}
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
          {present
            ? tr("Ninguna app está usando el micrófono", "No app is using the microphone")
            : tr("No hay ningún micrófono conectado", "No microphone connected")}
        </p>
      {/each}
      {#if present && mic.meterNote}
        {@const note = meterNote(mic.meterNote)}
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
