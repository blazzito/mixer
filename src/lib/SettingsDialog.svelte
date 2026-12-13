<script lang="ts">
  // Configuración, por secciones en una barra lateral: General (tema e
  // inicio), Micrófono (su atajo), Avisos, Dispositivos (cada salida y
  // micrófono en su tarjeta: estado, Mejorar sonido o Mejorar voz y sus
  // acciones; y restablecer el audio) y Acerca de (versión, novedades y
  // privacidad).
  // Se abre con el engranaje de la ventana o con "Configuración…" en la bandeja.
  // Cada cambio se aplica al momento (Rust lo guarda y sincroniza la bandeja).
  import { tr } from "./i18n.svelte";
  import { onMount } from "svelte";
  import {
    api,
    type MicHotkey,
    type MicHotkeyMode,
    type OsdSettings,
    type Device,
    type DevicesOverview,
    type LanguageSetting,
    type SoundOutput,
    type Theme,
  } from "./api";
  import { deviceIcon, shortDeviceName } from "./devices";
  import EffectsNotice from "./EffectsNotice.svelte";
  import { blocksTyping, comboLabel, isAllowedKey, modes, osdPositions } from "./hotkeys";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";
  import { mixer } from "./mixer.svelte";
  import SoundPanel from "./SoundPanel.svelte";

  let dialog: HTMLDialogElement | undefined = $state();
  let closeButton: HTMLButtonElement | undefined = $state();
  let version = $state<string | null>(null);

  const settings = $derived(mixer.data?.settings);

  type Page = "general" | "mic" | "osd" | "devices" | "about";
  function pages(): { id: Page; label: string; icon: IconName }[] {
    return [
      { id: "general", label: tr("General", "General"), icon: "sliders" },
      { id: "mic", label: tr("Micrófono", "Microphone"), icon: "mic" },
      { id: "osd", label: tr("Avisos", "Notices"), icon: "bell" },
      { id: "devices", label: tr("Dispositivos", "Devices"), icon: "headphones" },
      { id: "about", label: tr("Acerca de", "About"), icon: "info" },
    ];
  }

  function languages(): { value: LanguageSetting; label: string }[] {
    return [
      { value: "auto", label: tr("Automático", "Automatic") },
      { value: "es", label: "Español" },
      { value: "en", label: "English" },
    ];
  }
  let page = $state<Page>("general");

  // --- Mejorar voz del micrófono predeterminado (página Dispositivos) ---
  const mic = $derived(mixer.data?.mic);
  const voz = $derived(mic?.voz ?? null);
  const vozText = $derived.by(() => {
    if (mixer.vozInstalling) return tr("Instalando… (Windows pedirá permiso)", "Installing… (Windows will ask for permission)");
    switch (voz?.state) {
      case "on":
        return tr(
          "Activo: quita ruido, ecualiza y nivela tu voz para todas las apps.",
          "On: removes noise, equalizes and levels your voice for every app.",
        );
      case "off":
        return tr("Instalado, apagado.", "Installed, off.");
      case "notInstalled":
        return tr(
          "Sin instalar: quita el ruido de fondo y mejora tu voz en todas las apps.",
          "Not installed: removes background noise and improves your voice in every app.",
        );
      default:
        return tr("No disponible en esta copia de Mixer.", "Not available in this copy of Mixer.");
    }
  });

  // --- Dispositivos deshabilitados o desconectados ---
  type Hidden = { id: string; name: string; kind: Device["kind"]; mic: boolean; missing: boolean };
  const hidden = $derived.by((): Hidden[] => {
    const d = mixer.data;
    if (!d) return [];
    const of = (list: Device[], isMic: boolean, missing: boolean): Hidden[] =>
      list.map((x) => ({ id: x.id, name: x.name, kind: x.kind, mic: isMic, missing }));
    return [
      ...of(d.disabledDevices, false, false),
      ...of(d.mic.disabledDevices, true, false),
      ...of(d.missingDevices, false, true),
      ...of(d.mic.missingDevices, true, true),
    ];
  });
  const canToggle = $derived(mixer.data?.mic.policyAvailable ?? false);
  const hiddenOutputs = $derived(hidden.filter((d) => !d.mic));
  /** La sección de deshabilitados y desconectados, desplegada. */
  let showHidden = $state(false);
  const hiddenInputs = $derived(hidden.filter((d) => d.mic));
  const sameId = (a: string | null | undefined, b: string | null | undefined): boolean =>
    !!a && !!b && a.toLowerCase() === b.toLowerCase();

  function soundText(output: SoundOutput): string {
    if (soundBusy === output.id)
      return tr(
        "Instalando… Windows pedirá permiso y el audio se corta unos segundos.",
        "Installing… Windows will ask for permission and audio cuts out for a few seconds.",
      );
    if (soundConfirm === output.id)
      return tr(
        "Pide permiso de administrador y reinicia el audio unos segundos.",
        "It asks for administrator permission and restarts audio for a few seconds.",
      );
    switch (output.sound.state) {
      case "on":
        return tr("Activo", "On");
      case "off":
        return tr("Instalado, apagado", "Installed, off");
      case "notInstalled":
        return tr("Sin instalar", "Not installed");
      default:
        return tr("No disponible en esta copia de Mixer", "Not available in this copy of Mixer");
    }
  }

  /** Vuelve a mostrar las novedades de esta versión. */
  function showNotes(): void {
    api.releaseNotes().then(
      (notes) => {
        if (mixer.data) mixer.data.updateNotes = notes;
      },
      (e: unknown) => mixer.showError(e),
    );
  }

  function themes(): { value: Theme; label: string }[] {
    return [
      { value: "dark", label: tr("Oscuro", "Dark") },
      { value: "light", label: tr("Claro", "Light") },
    ];
  }

  onMount(() => {
    api.appVersion().then(
      (v) => (version = v),
      () => (version = null),
    );
    loadOutputs();
  });

  // --- Mejorar sonido ---
  let overview = $state<DevicesOverview | null>(null);
  /** Salida a la que se le está pidiendo confirmar la instalación. */
  let soundConfirm = $state<string | null>(null);
  /** Salida que se está instalando (el ayudante tarda unos segundos). */
  let soundBusy = $state<string | null>(null);
  let soundError = $state<string | null>(null);
  /** Salida con el panel abierto. */
  let soundPanel = $state<SoundOutput | null>(null);

  function loadOutputs(): void {
    api.getDevicesOverview().then(
      (next) => (overview = next),
      () => (overview = { outputs: [], inputs: [] }),
    );
  }

  // Si se conecta, se habilita o cambia algún dispositivo, se vuelve a pedir.
  $effect(() => {
    void mixer.data?.devices.length;
    void mixer.data?.mic.devices.length;
    void mixer.data?.mic.defaultDeviceId;
    void mixer.data?.mic.voz?.state;
    loadOutputs();
  });

  async function installSound(output: SoundOutput): Promise<void> {
    soundConfirm = null;
    soundError = null;
    soundBusy = output.id;
    try {
      await api.installSound(output.id);
      // Recién instalado: se abre su panel para elegir qué usar.
      soundPanel = output;
    } catch (e) {
      soundError = String(e);
    } finally {
      soundBusy = null;
      loadOutputs();
    }
  }

  async function toggleSound(output: SoundOutput, on: boolean): Promise<void> {
    const current = output.sound.settings;
    if (!current) return;
    soundError = null;
    try {
      await api.setSoundSettings(output.id, { ...$state.snapshot(current), enabled: on });
    } catch (e) {
      soundError = String(e);
    }
    loadOutputs();
  }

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

  // --- Atajo del micrófono ---
  const hotkey = $derived(mixer.data?.micHotkey ?? null);
  let recording = $state(false);
  let hotkeyError = $state<string | null>(null);
  /** Modo y sonido elegidos antes de tener atajo. */
  let pendingMode = $state<MicHotkeyMode>("toggle");
  let pendingSound = $state(true);
  const mode = $derived(hotkey?.mode ?? pendingMode);
  const sound = $derived(hotkey?.sound ?? pendingSound);
  const MODIFIER_KEYS = new Set([0x10, 0x11, 0x12, 0x5b, 0x5c]);

  async function applyHotkey(next: MicHotkey | null): Promise<void> {
    hotkeyError = null;
    try {
      await mixer.setMicHotkey(next);
    } catch (e) {
      hotkeyError = String(e);
    }
  }

  function onRecordKey(e: KeyboardEvent): void {
    if (!recording) return;
    // Mientras se graba, ninguna tecla hace otra cosa (ni Esc cierra el diálogo).
    e.preventDefault();
    e.stopPropagation();
    const key = e.keyCode;
    if (e.key === "Escape" && !e.ctrlKey && !e.altKey && !e.shiftKey) {
      recording = false;
      return;
    }
    if (MODIFIER_KEYS.has(key)) return; // falta la tecla principal
    if (!isAllowedKey(key)) {
      hotkeyError = "Esa tecla no sirve como atajo.";
      return;
    }
    recording = false;
    void applyHotkey({ key, ctrl: e.ctrlKey, alt: e.altKey, shift: e.shiftKey, mode, sound });
  }

  function setMode(next: MicHotkeyMode): void {
    pendingMode = next;
    if (hotkey) void applyHotkey({ ...hotkey, mode: next });
  }

  function setOsd(patch: Partial<OsdSettings>): void {
    if (!settings) return;
    void mixer.updateSettings({ osd: { ...settings.osd, ...patch } });
  }

  function setSound(next: boolean): void {
    pendingSound = next;
    if (hotkey) void applyHotkey({ ...hotkey, sound: next });
  }

  function resetAudio(): void {
    close();
    mixer.confirmingReset = true;
  }
</script>

{#snippet hiddenCard(device: Hidden)}
  <div class="device off">
    <div class="device-head">
      <span class="device-icon" class:missing={device.missing}>
        <Icon name={device.missing ? "warning" : deviceIcon(device)} size={16} />
      </span>
      <span class="device-name" title={device.name}>{shortDeviceName(device.name)}</span>
      <span class="kind">{device.mic ? tr("Micrófono", "Microphone") : tr("Salida", "Output")}</span>
      <span class="status" class:warn={device.missing}>
        {device.missing ? tr("Desconectado", "Disconnected") : tr("Deshabilitado", "Disabled")}
      </span>
      <span class="actions">
        {#if device.missing}
          <button
            type="button"
            class="secondary"
            title={tr(
              "Mixer deja de recordarlo; si lo vuelves a conectar, aparece de nuevo",
              "Mixer stops remembering it; if you plug it in again, it shows up again",
            )}
            onclick={() => mixer.forgetDevice(device.id, device.mic)}
          >
            {tr("Olvidar", "Forget")}
          </button>
        {:else}
          <button
            type="button"
            class="secondary"
            disabled={!canToggle}
            title={tr("Lo vuelve a habilitar en Windows", "Enables it again in Windows")}
            onclick={() => mixer.setDeviceEnabled(device.id, true, device.mic)}
          >
            {tr("Habilitar", "Enable")}
          </button>
        {/if}
      </span>
    </div>
  </div>
{/snippet}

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
        <h2 id="settings-title">{tr("Configuración", "Settings")}</h2>
        <button
          type="button"
          class="icon-button"
          aria-label={tr("Cerrar configuración", "Close settings")}
          bind:this={closeButton}
          onclick={close}
        >
          <Icon name="close" size={16} />
        </button>
      </header>

      <div class="layout">
        <nav aria-label={tr("Secciones de la configuración", "Settings sections")}>
          {#each pages() as p (p.id)}
            <button
              type="button"
              class:current={page === p.id}
              aria-current={page === p.id ? "page" : undefined}
              onclick={() => (page = p.id)}
            >
              <Icon name={p.icon} size={16} />
              {p.label}
            </button>
          {/each}
        </nav>

      <!-- Solo esto se desplaza; el título y la barra lateral quedan fijos. -->
      <div class="body">
      {#if page === "general"}
      <section aria-labelledby="settings-look">
        <h3 id="settings-look">{tr("Apariencia", "Appearance")}</h3>
        <div class="row">
          <span class="label" id="theme-label">{tr("Tema", "Theme")}</span>
          <div class="segmented" role="radiogroup" aria-labelledby="theme-label">
            {#each themes() as theme (theme.value)}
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

      <section aria-labelledby="settings-language">
        <h3 id="settings-language">{tr("Idioma", "Language")}</h3>
        <div class="row stacked">
          <span class="text">
            <span class="label" id="language-label">{tr("Idioma de Mixer", "Mixer's language")}</span>
            <span class="hint">{tr("Automático usa el idioma de Windows.", "Automatic uses the Windows language.")}</span>
          </span>
          <div class="segmented" role="radiogroup" aria-labelledby="language-label">
            {#each languages() as option (option.value)}
              <label class:checked={settings.language === option.value}>
                <input
                  type="radio"
                  name="language"
                  value={option.value}
                  checked={settings.language === option.value}
                  onchange={() => mixer.updateSettings({ language: option.value })}
                />
                {option.label}
              </label>
            {/each}
          </div>
        </div>
      </section>

      <section aria-labelledby="settings-start">
        <h3 id="settings-start">{tr("Inicio", "Startup")}</h3>
        <label class="row">
          <span class="text">
            <span class="label">{tr("Iniciar con Windows", "Start with Windows")}</span>
            <span class="hint">{tr("Mixer se abre solo al iniciar sesión.", "Mixer opens on its own when you sign in.")}</span>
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
            <span class="label">{tr("Iniciar minimizado", "Start minimized")}</span>
            <span class="hint">{tr("Al iniciar con Windows, queda solo en la bandeja.", "When starting with Windows, it stays in the tray only.")}</span>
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

      <section aria-labelledby="settings-taskbar">
        <h3 id="settings-taskbar">{tr("Barra de tareas", "Taskbar")}</h3>
        <label class="row">
          <span class="text">
            <span class="label">{tr("Icono siempre visible", "Always show the icon")}</span>
            <span class="hint">{tr("Mixer se queda junto al reloj, en vez de dentro de la flecha.", "Mixer stays next to the clock instead of inside the arrow.")}</span>
          </span>
          <input
            type="checkbox"
            role="switch"
            checked={settings.trayVisible ?? true}
            onchange={(e) => mixer.updateSettings({ trayVisible: e.currentTarget.checked })}
          />
        </label>
      </section>
      {:else if page === "mic"}
      <section aria-labelledby="settings-mic">
        <h3 id="settings-mic">{tr("Atajo del micrófono", "Microphone shortcut")}</h3>
        <div class="row">
          <span class="text">
            <span class="label">
              {recording ? tr("Pulsa la combinación…", "Press the combination…") : hotkey ? comboLabel(hotkey) : tr("Sin atajo", "No shortcut")}
            </span>
            <span class="hint">
              {recording
                ? tr("Esc para cancelar.", "Esc to cancel.")
                : tr(
                    "Funciona en cualquier app. La combinación deja de llegar a las demás apps.",
                    "It works in any app. The combination no longer reaches the other apps.",
                  )}
            </span>
          </span>
          <span class="actions">
            <button
              type="button"
              class="secondary"
              class:recording
              onclick={() => {
                hotkeyError = null;
                recording = !recording;
              }}
              onkeydown={onRecordKey}
              onblur={() => (recording = false)}
            >
              {recording ? tr("Esperando…", "Waiting…") : hotkey ? tr("Cambiar", "Change") : tr("Elegir atajo", "Choose shortcut")}
            </button>
            {#if hotkey && !recording}
              <button type="button" class="secondary" onclick={() => applyHotkey(null)}>
                {tr("Quitar", "Remove")}
              </button>
            {/if}
          </span>
        </div>
        {#if hotkeyError}
          <p class="note error" role="alert">{hotkeyError}</p>
        {:else if hotkey && blocksTyping(hotkey)}
          <p class="note">
            {#if hotkey.ctrl && hotkey.alt}
              {tr(
                `Ctrl + Alt equivale a AltGr: con ${comboLabel(hotkey)}, el carácter de AltGr en esa tecla (como @ o #) ya no se escribe en ninguna app. Mejor con Ctrl + Shift o Alt + Shift, o una tecla poco usada (Pausa, Bloq Despl, F13–F24).`,
                `Ctrl + Alt is the same as AltGr: with ${comboLabel(hotkey)}, the AltGr character on that key (such as @ or #) can no longer be typed in any app. Better with Ctrl + Shift or Alt + Shift, or a rarely used key (Pause, Scroll Lock, F13–F24).`,
              )}
            {:else}
              {tr(
                `Con ${comboLabel(hotkey)} solo, esa tecla ya no se escribe en ninguna app. Mejor con Ctrl o Alt, o una tecla poco usada (Pausa, Bloq Despl, F13–F24).`,
                `With ${comboLabel(hotkey)} alone, that key can no longer be typed in any app. Better with Ctrl or Alt, or a rarely used key (Pause, Scroll Lock, F13–F24).`,
              )}
            {/if}
          </p>
        {/if}
        <div class="modes" role="radiogroup" aria-label={tr("Qué hace el atajo", "What the shortcut does")}>
          {#each modes() as option (option.value)}
            <label class="row mode" class:checked={mode === option.value}>
              <input
                type="radio"
                name="mic-mode"
                value={option.value}
                checked={mode === option.value}
                onchange={() => setMode(option.value)}
              />
              <span class="text">
                <span class="label">{option.label}</span>
                <span class="hint">{option.hint}</span>
              </span>
            </label>
          {/each}
        </div>
        <label class="row">
          <span class="text">
            <span class="label">{tr("Sonido al silenciar y activar", "Sound when muting and unmuting")}</span>
            <span class="hint">{tr("Un tono corto, para saber el estado sin mirar.", "A short tone, to know the state without looking.")}</span>
          </span>
          <input
            type="checkbox"
            role="switch"
            checked={sound}
            onchange={(e) => setSound(e.currentTarget.checked)}
          />
        </label>
      </section>

      {:else if page === "osd"}
      <section aria-labelledby="settings-osd">
        <h3 id="settings-osd">{tr("Avisos en pantalla", "On-screen notices")}</h3>
        <div class="row stacked">
          <span class="text">
            <span class="label" id="osd-label">{tr("Posición", "Position")}</span>
            <span class="hint">
              {tr(
                "Encima de todo, también de juegos en ventana sin bordes. No toman el foco.",
                "On top of everything, borderless windowed games too. They don't take focus.",
              )}
            </span>
          </span>
          <div class="segmented" role="radiogroup" aria-labelledby="osd-label">
            {#each osdPositions() as option (option.value)}
              <label class:checked={settings.osd.position === option.value}>
                <input
                  type="radio"
                  name="osd-position"
                  value={option.value}
                  checked={settings.osd.position === option.value}
                  onchange={() => setOsd({ position: option.value })}
                />
                {option.label}
              </label>
            {/each}
          </div>
        </div>
        <label class="row">
          <span class="text">
            <span class="label">{tr("Micrófono", "Microphone")}</span>
            <span class="hint">{tr("Al silenciarlo o activarlo con su atajo.", "When muting or unmuting it with its shortcut.")}</span>
          </span>
          <input
            type="checkbox"
            role="switch"
            checked={settings.osd.mic}
            onchange={(e) => setOsd({ mic: e.currentTarget.checked })}
          />
        </label>
        <label class="row">
          <span class="text">
            <span class="label">{tr("Volumen", "Volume")}</span>
            <span class="hint">{tr("Al mover con el dial el canal marcado.", "When the dial moves the marked channel.")}</span>
          </span>
          <input
            type="checkbox"
            role="switch"
            checked={settings.osd.volume}
            onchange={(e) => setOsd({ volume: e.currentTarget.checked })}
          />
        </label>
        <label class="row">
          <span class="text">
            <span class="label">{tr("Dispositivos", "Devices")}</span>
            <span class="hint">{tr("Al conectar o desconectar uno: dice por dónde sigue el sonido.", "When one is connected or disconnected: it says where the sound goes.")}</span>
          </span>
          <input
            type="checkbox"
            role="switch"
            checked={settings.osd.devices}
            onchange={(e) => setOsd({ devices: e.currentTarget.checked })}
          />
        </label>
      </section>
      {:else if page === "devices"}
      <EffectsNotice />
      <section aria-labelledby="settings-inputs">
        <h3 id="settings-inputs">{tr("Micrófonos", "Microphones")}</h3>
        <p class="note info">
          {tr(
            "Mejorar voz: quita el ruido de fondo, ecualiza y nivela tu voz en todas las apps. Se ajusta en el micrófono predeterminado.",
            "Enhance voice: removes background noise, equalizes and levels your voice in every app. It's adjusted on the default microphone.",
          )}
        </p>
        {#each overview?.inputs ?? [] as input (input.id)}
          {@const isDefault = sameId(input.id, mic?.defaultDeviceId)}
          {@const state = isDefault ? (voz?.state ?? input.voz) : input.voz}
          <div class="device">
            <div class="device-head">
              <span class="device-icon"><Icon name={deviceIcon(input)} size={16} /></span>
              <span class="device-name" title={input.name}>{shortDeviceName(input.name)}</span>
              <span class="status ok">{isDefault ? tr("Predeterminado", "Default") : tr("Conectado", "Connected")}</span>
            </div>
            <div class="feature">
              <span class="text">
                <span class="label">{tr("Mejorar voz", "Enhance voice")}</span>
                <span class="hint">
                  {#if isDefault}
                    {vozText}
                  {:else if state === "on" || state === "off"}
                    {tr("Instalado. Para ajustarlo, usa este micrófono.", "Installed. To adjust it, use this microphone.")}
                  {:else if state === "notInstalled"}
                    {tr("Sin instalar. Para instalarlo, usa este micrófono.", "Not installed. To install it, use this microphone.")}
                  {:else}
                    {tr("No disponible en esta copia de Mixer.", "Not available in this copy of Mixer.")}
                  {/if}
                </span>
              </span>
              <span class="actions">
                {#if !isDefault}
                  <button
                    type="button"
                    class="secondary"
                    disabled={!canToggle}
                    onclick={() => mixer.setMicDevice(input.id)}
                  >
                    {tr("Usar este micrófono", "Use this microphone")}
                  </button>
                {:else if state === "on" || state === "off"}
                  <button type="button" class="secondary" onclick={() => (mixer.vozPanelOpen = true)}>
                    {tr("Ajustar", "Adjust")}
                  </button>
                  <input
                    type="checkbox"
                    role="switch"
                    aria-label={tr("Mejorar voz", "Enhance voice")}
                    checked={state === "on"}
                    disabled={mixer.vozInstalling}
                    onchange={() => mixer.toggleVoz()}
                  />
                {:else if state === "notInstalled"}
                  <button
                    type="button"
                    class="secondary"
                    disabled={mixer.vozInstalling}
                    onclick={() => mixer.toggleVoz()}
                  >
                    {tr("Instalar…", "Install…")}
                  </button>
                {/if}
              </span>
            </div>
          </div>
        {/each}
      </section>

      <section aria-labelledby="settings-outputs">
        <h3 id="settings-outputs">{tr("Salidas", "Outputs")}</h3>
        <p class="note info">
          {tr(
            "Mejorar sonido: ecualizador, nivelar volumen, subir volumen y protección de oídos para todo lo que suena por esa salida. Instalarlo pide permiso de administrador una vez.",
            "Enhance sound: equalizer, volume leveling, volume boost and ear protection for everything playing through that output. Installing it asks for administrator permission once.",
          )}
        </p>
        {#if overview === null}
          <p class="note info">{tr("Cargando…", "Loading…")}</p>
        {/if}
        {#each overview?.outputs ?? [] as output (output.id)}
          {@const state = output.sound.state}
          <div class="device">
            <div class="device-head">
              <span class="device-icon"><Icon name={deviceIcon(output)} size={16} /></span>
              <span class="device-name" title={output.name}>{shortDeviceName(output.name)}</span>
              <span class="status ok">
                {sameId(output.id, mixer.data?.defaultDeviceId) ? tr("Predeterminada", "Default") : tr("Conectada", "Connected")}
              </span>
            </div>
            <div class="feature">
              <span class="text">
                <span class="label">{tr("Mejorar sonido", "Enhance sound")}</span>
                <span class="hint">{soundText(output)}</span>
              </span>
              <span class="actions">
                {#if soundBusy === output.id}
                  <!-- Esperando al instalador. -->
                {:else if soundConfirm === output.id}
                  <button type="button" class="secondary" onclick={() => (soundConfirm = null)}>
                    {tr("Cancelar", "Cancel")}
                  </button>
                  <button type="button" class="secondary" onclick={() => installSound(output)}>
                    {tr("Instalar", "Install")}
                  </button>
                {:else if state === "on" || state === "off"}
                  <button type="button" class="secondary" onclick={() => (soundPanel = output)}>
                    {tr("Ajustar", "Adjust")}
                  </button>
                  <input
                    type="checkbox"
                    role="switch"
                    aria-label={tr(`Mejorar sonido en ${output.name}`, `Enhance sound on ${output.name}`)}
                    checked={state === "on"}
                    onchange={(e) => toggleSound(output, e.currentTarget.checked)}
                  />
                {:else if state === "notInstalled"}
                  <button
                    type="button"
                    class="secondary"
                    disabled={soundBusy !== null}
                    onclick={() => (soundConfirm = output.id)}
                  >
                    {tr("Instalar…", "Install…")}
                  </button>
                {/if}
              </span>
            </div>
          </div>
        {/each}
        {#if soundError}
          <p class="note error">{soundError}</p>
        {/if}
      </section>

      {#if hidden.length > 0}
        <section aria-labelledby="settings-hidden">
          <button
            type="button"
            class="fold"
            aria-expanded={showHidden}
            onclick={() => (showHidden = !showHidden)}
          >
            <h3 id="settings-hidden">{tr("Deshabilitados y desconectados", "Disabled and disconnected")} ({hidden.length})</h3>
            <span class="fold-chevron" class:open={showHidden}><Icon name="chevron" size={14} /></span>
          </button>
          {#if showHidden}
            {#each [...hiddenInputs, ...hiddenOutputs] as device (device.id)}
              {@render hiddenCard(device)}
            {/each}
          {/if}
        </section>
      {/if}

      <section aria-labelledby="settings-audio">
        <h3 id="settings-audio">{tr("Audio", "Audio")}</h3>
        <div class="row">
          <span class="text">
            <span class="label">{tr("Restablecer audio de Windows", "Reset Windows audio")}</span>
            <span class="hint">{tr("Todas las apps al predeterminado y al 100 %.", "Every app back to the default and at 100%.")}</span>
          </span>
          <button type="button" class="secondary" onclick={resetAudio}>Restablecer…</button>
        </div>
      </section>
      {:else}
      <section aria-labelledby="settings-updates">
        <h3 id="settings-updates">Mixer</h3>
        <div class="row">
          <span class="text">
            <span class="label">{tr("Versión", "Version")} {version ?? "—"}</span>
            <span class="hint">{tr("Las actualizaciones se publican en GitHub.", "Updates are published on GitHub.")}</span>
          </span>
          <button type="button" class="secondary" onclick={checkUpdates}>
            {tr("Buscar actualizaciones", "Check for updates")}
          </button>
        </div>
        <label class="row">
          <span class="text">
            <span class="label">{tr("Avisar si hay una versión nueva", "Tell me about new versions")}</span>
            <span class="hint">{tr("La busca en GitHub al abrir Mixer. No descarga nada sin tu permiso.", "Looks on GitHub when Mixer opens. Nothing is downloaded without your permission.")}</span>
          </span>
          <input
            type="checkbox"
            role="switch"
            checked={settings.checkUpdates}
            onchange={(e) => mixer.updateSettings({ checkUpdates: e.currentTarget.checked })}
          />
        </label>
        <div class="row">
          <span class="text">
            <span class="label">{tr("Novedades de esta versión", "What's new in this version")}</span>
            <span class="hint">{tr("Lo que trajo la última actualización.", "What the last update brought.")}</span>
          </span>
          <button type="button" class="secondary" onclick={showNotes}>{tr("Ver novedades", "See what's new")}</button>
        </div>
      </section>

      <section aria-labelledby="settings-privacy">
        <h3 id="settings-privacy">{tr("Privacidad", "Privacy")}</h3>
        <ul class="facts">
          <li>{tr("Sin cuentas ni telemetría.", "No accounts or telemetry.")}</li>
          <li>{tr(
              "Solo se conecta a internet para buscar actualizaciones en GitHub: al abrirse (se puede apagar) y cuando lo pides.",
              "It only goes online to look for updates on GitHub: when it opens (you can turn it off) and when you ask.",
            )}</li>
          <li>
            {tr(
              "No graba ni guarda audio: Mejorar voz y Mejorar sonido lo procesan al vuelo.",
              "It doesn't record or save audio: Enhance voice and Enhance sound process it on the fly.",
            )}
          </li>
          <li>
            {tr(
              "Guarda su configuración en %APPDATA%\\Mixer; los ajustes de Mejorar voz y Mejorar sonido, en HKLM\\SOFTWARE\\Mixer.",
              "It keeps its settings in %APPDATA%\\Mixer; Enhance voice and Enhance sound settings, in HKLM\\SOFTWARE\\Mixer.",
            )}
          </li>
          <li>
            {tr(
              "Solo pide permiso de administrador para instalar o quitar Mejorar voz y Mejorar sonido.",
              "It only asks for administrator permission to install or remove Enhance voice and Enhance sound.",
            )}
          </li>
        </ul>
      </section>
      {/if}














      </div>
      </div>
    </div>
  {/if}
</dialog>

{#if soundPanel}
  <SoundPanel
    deviceId={soundPanel.id}
    deviceName={soundPanel.name}
    onclose={() => {
      soundPanel = null;
      loadOutputs();
    }}
  />
{/if}

<style>
  .actions {
    display: flex;
    gap: 6px;
    flex-shrink: 0;
  }

  .secondary.recording {
    border-color: var(--master);
    color: var(--master);
  }

  .note {
    margin: 0;
    padding: 0 2px;
    color: var(--warning-text);
    font-size: 12px;
    line-height: 1.4;
  }

  .note.error {
    color: var(--danger-text);
  }

  .note.info {
    color: var(--text-secondary);
  }

  .device-icon {
    display: grid;
    place-items: center;
    flex-shrink: 0;
    color: var(--text-secondary);
  }

  .modes {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .layout {
    flex: 1;
    display: grid;
    grid-template-columns: 180px 1fr;
    gap: var(--space-4);
    min-height: 0;
  }

  nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding-right: var(--space-3);
    border-right: 1px solid var(--border);
  }

  nav button {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 36px;
    padding: 0 10px;
    border: none;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text-secondary);
    font: inherit;
    font-size: 13px;
    text-align: left;
    cursor: pointer;
  }

  nav button:hover {
    background: var(--overlay-1);
    color: var(--text);
  }

  nav button.current {
    background: color-mix(in srgb, var(--master) 16%, transparent);
    color: var(--text-strong);
    font-weight: 600;
  }

  nav button:focus-visible {
    outline: 2px solid var(--master);
    outline-offset: -2px;
  }

  /* La primera sección de cada página sin la raya de arriba. */
  .body > section:first-child {
    padding-top: 0;
    border-top: none;
  }

  .device-icon.missing {
    color: var(--warning);
  }

  .device {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg-window);
  }

  .device-head {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 44px;
    padding: 6px 12px;
  }

  .device-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    font-size: 13px;
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .device.off .device-name {
    color: var(--text-secondary);
    font-weight: 500;
  }

  .status {
    flex-shrink: 0;
    padding: 2px 8px;
    border-radius: 999px;
    background: var(--overlay-1);
    color: var(--text-secondary);
    font-size: 11px;
  }

  .status.ok {
    color: color-mix(in srgb, var(--meter) var(--accent-text-mix), #000);
  }

  .status.warn {
    color: var(--warning-text);
  }

  .feature {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: 8px 12px 10px 38px;
    border-top: 1px solid var(--border);
  }

  .feature .text {
    flex: 1;
  }

  .kind {
    flex-shrink: 0;
    color: var(--text-secondary);
    font-size: 11px;
  }

  /* Título de una sección que se despliega. */
  .fold {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }

  .fold h3 {
    margin: 0;
  }

  .fold:hover h3 {
    color: var(--text);
  }

  .fold-chevron {
    display: flex;
    color: var(--text-secondary);
    transition: transform 120ms ease;
  }

  .fold-chevron.open {
    transform: rotate(180deg);
  }

  .fold:focus-visible {
    outline: 2px solid var(--master);
    outline-offset: 2px;
  }

  .facts {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 0;
    padding-left: 18px;
    color: var(--text-secondary);
    font-size: 12.5px;
    line-height: 1.45;
  }

  .body {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    min-height: 0;
    margin-right: calc(-1 * var(--space-2));
    padding-right: var(--space-2);
    overflow-y: auto;
  }

  /* Texto arriba y opciones debajo (no caben al lado). */
  .row.stacked {
    flex-direction: column;
    align-items: stretch;
    gap: var(--space-2);
  }

  .row.mode {
    justify-content: flex-start;
    gap: 10px;
    cursor: pointer;
  }

  /* Separados del borde: el área con scroll recorta lo que se sale. */
  .row.mode input {
    margin: 2px 0 0 4px;
    accent-color: var(--master);
  }

  dialog {
    /* El tamaño lo limita .card; el diálogo en sí nunca se desplaza. */
    max-height: none;
    overflow: hidden;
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
    width: min(860px, calc(100vw - 48px));
    height: min(620px, calc(100vh - var(--titlebar-h) - 64px));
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
