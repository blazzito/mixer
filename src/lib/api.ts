// Llamadas a los comandos de Rust y suscripción a sus eventos.
// Toda la validación la hace Rust; aquí solo se tipan los datos.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

/** El Maestro: volumen y silencio de Windows de la salida predeterminada. */
export interface Master {
  /** null si no hay salida o Windows no deja leer su volumen. */
  volume: number | null;
  muted: boolean;
}

export interface Channel {
  id: string;
  name: string;
  icon: string;
  color: string;
  /** La salida preferida (la primera de `deviceOrder`), o null si el canal
   * sigue al predeterminado de Windows. */
  deviceId: string | null;
  /** Prioridad de salidas: suena la primera conectada. */
  deviceOrder: string[];
  volume: number;
  muted: boolean;
  /** false si tiene un dispositivo guardado que no está conectado. */
  connected: boolean;
  /** Tipos de app que recibe solo al sonar por primera vez. */
  autoKinds: AppKind[];
}

/** Tipos de app que Mixer reconoce para mandarlas a su canal. */
export type AppKind = "game" | "chat" | "browser" | "media";

export type DeviceKind =
  | "headphones"
  | "speakers"
  | "display"
  | "digital"
  | "microphone"
  | "other";

export interface Device {
  id: string;
  name: string;
  kind: DeviceKind;
}

export interface AppInfo {
  exe: string;
  /** Nombre legible (descripción del .exe o el exe sin extensión). */
  name: string;
  channelId: string | null;
  running: boolean;
  active: boolean;
}

export type Theme = "dark" | "light";

export interface Settings {
  startWithWindows: boolean;
  startMinimized: boolean;
  theme: Theme;
  /** Avisos en pantalla: dónde salen y cuáles. */
  osd: OsdSettings;
  /** Idioma elegido ("auto" = el de Windows). */
  language: LanguageSetting;
  /** Icono siempre visible junto al reloj (null: aún sin activar). */
  trayVisible: boolean | null;
  /** Buscar una versión nueva al abrir Mixer (solo avisa). */
  checkUpdates: boolean;
}

export type LanguageSetting = "auto" | "es" | "en";

export interface OsdSettings {
  position: OsdPosition;
  /** Al silenciar o activar el micrófono con su atajo. */
  mic: boolean;
  /** Al mover con el dial el canal marcado. */
  volume: boolean;
  /** Al conectar o desconectar un dispositivo. */
  devices: boolean;
}

/** Notas de la versión recién instalada (texto del release de GitHub). */
export interface UpdateNotes {
  version: string;
  notes: string;
}

/** Una app que está usando un micrófono. */
export interface MicApp {
  exe: string;
  name: string;
}

/** "Mejorar voz" en un micrófono: falta el instalador, no está instalado,
 * encendido o apagado. */
export type VozState = "unavailable" | "notInstalled" | "on" | "off";

export interface VozView {
  state: VozState;
  /** Sus ajustes si está instalado (para el resumen de la tarjeta). */
  settings: VozSettings | null;
  /** Sin instalar: lo que Windows tiene puesto en el micrófono que puede
   * impedir el efecto, o null si nada. */
  windowsFx: WindowsFx | null;
}

/** "enhancement": una mejora elegida (Voice Clarity); "effectsOff": las
 * mejoras de audio apagadas en este micrófono. */
export type WindowsFx = "enhancement" | "effectsOff";

/** Tipo de banda del ecualizador. */
export type BandShape = "peak" | "lowShelf" | "highShelf" | "lowCut" | "highCut";

export interface VozBand {
  on: boolean;
  shape: BandShape;
  hz: number;
  /** Décimas de dB. */
  db: number;
  /** Centésimas. */
  q: number;
}

/** Preajuste propio del ecualizador. */
export interface VozPreset {
  name: string;
  bands: VozBand[];
}

/** Medidores de "Mejorar voz" (lo que publica el efecto ~30 veces por segundo). */
export interface VozMeters {
  /** Lo que entra y sale (dBFS). */
  inputDb: number;
  outputDb: number;
  /** Cuánto baja cada bloque (dB, 0 o más). */
  noiseRemovedDb: number;
  /** Lo que le llega a la puerta (dBFS). */
  gateInDb: number;
  gateDb: number;
  deessDb: number;
  levelDb: number;
  /** Ganancia aplicada (dB, con signo). */
  gainDb: number;
  limiterDb: number;
  /** dBFS en 64 bandas de 20 Hz a 20 kHz (escala logarítmica). */
  spectrum: number[];
}

/** Bloques que se pueden reordenar. */
export type VozBlock = "gate" | "eq" | "deEsser" | "level";

/** Todos los ajustes de "Mejorar voz" de un micrófono (Rust los acota). */
/** Ajustes de "Mejorar sonido" en una salida (Rust los valida y acota). */
export interface SoundSettings {
  enabled: boolean;
  eq: boolean;
  bands: VozBand[];
  level: boolean;
  /** 0-100. */
  levelAmount: number;
  /** "Subir volumen". */
  boost: boolean;
  /** 100-300 %. */
  boostPct: number;
  /** "Protección de oídos". */
  protect: boolean;
  /** Tope en dB bajo el máximo (1-30). */
  protectDb: number;
}

/** Una salida con su estado de "Mejorar sonido" (Configuración). */
/** Si los efectos necesitan un arreglo. */
export interface EffectsHealth {
  lost: {
    feature: "voice" | "sound";
    /** La quitó Windows, o el dispositivo volvió con otro código. */
    reason: "removed" | "moved";
    id: string;
    name: string;
  }[];
  /** El efecto instalado es de una versión anterior. */
  outdated: boolean;
  /** El usuario ya descartó este aviso. */
  dismissed: boolean;
}

/** Otro dispositivo con el efecto, para "Copiar ajustes de…". */
export interface EffectSource<S> {
  id: string;
  name: string;
  settings: S;
}

export interface SoundOutput {
  id: string;
  name: string;
  kind: DeviceKind;
  sound: { state: VozState; settings: SoundSettings | null };
}

/** Configuración > Dispositivos: salidas con su Mejorar sonido y
 * micrófonos con el estado de su Mejorar voz. */
export interface DevicesOverview {
  outputs: SoundOutput[];
  inputs: { id: string; name: string; kind: DeviceKind; voz: VozState }[];
}

export interface VozSettings {
  enabled: boolean;
  highPass: boolean;
  cutoffHz: number;
  /** Supresión de ruido, 0-100. */
  noise: number;
  gate: boolean;
  /** Umbral en dB bajo cero (50 = -50 dBFS). */
  gateDb: number;
  gateOpenMs: number;
  gateCloseMs: number;
  eq: boolean;
  bands: VozBand[];
  deess: boolean;
  deessAmount: number;
  level: boolean;
  levelAmount: number;
  gain: boolean;
  gainAuto: boolean;
  /** Ganancia manual, décimas de dB. */
  gainDb: number;
  /** Objetivo de la automática, dB bajo cero. */
  gainTarget: number;
  order: VozBlock[];
}

/** Micrófono predeterminado de Windows (columna Micrófono). */
export interface MicState {
  devices: Device[];
  /** Prioridad de micrófonos (vacía si el usuario no ha ordenado). */
  deviceOrder: string[];
  /** Micrófonos deshabilitados en Windows. */
  disabledDevices: Device[];
  /** Micrófonos que Mixer recuerda y no están conectados. */
  missingDevices: Device[];
  defaultDeviceId: string | null;
  /** null si no hay micrófono o Windows no deja leer su volumen. */
  volume: number | null;
  muted: boolean;
  /** "Escuchar este dispositivo" de Windows. */
  listen: boolean;
  /** false si Windows no deja cambiar el micrófono ni "Escuchar". */
  policyAvailable: boolean;
  /** Por qué el medidor solo marca cuando otra app usa el micrófono:
   * Windows lo negó (privacidad), no se pudo abrir, o es Bluetooth. */
  meterNote: "privacy" | "unavailable" | "bluetooth" | null;
  apps: MicApp[];
  /** "Mejorar voz" en este micrófono; null sin micrófono. */
  voz: VozView | null;
}

export interface MixerState {
  master: Master;
  channels: Channel[];
  devices: Device[];
  /** Salidas deshabilitadas en Windows. */
  disabledDevices: Device[];
  /** Salidas que Mixer recuerda y no están conectadas. */
  missingDevices: Device[];
  defaultDeviceId: string | null;
  apps: AppInfo[];
  settings: Settings;
  /** Idioma en uso, ya resuelto. */
  language: "es" | "en";
  updateNotes: UpdateNotes | null;
  policyAvailable: boolean;
  /** Canal que mueve el dial (las teclas de volumen), o null. */
  dialChannelId: string | null;
  /** Atajo del micrófono, si está registrado. */
  micHotkey: MicHotkey | null;
  mic: MicState;
  /** Preajustes propios del ecualizador de "Mejorar voz". */
  vozPresets: VozPreset[];
  /** Preajustes propios del ecualizador de "Mejorar sonido". */
  soundPresets: VozPreset[];
  warnings: string[];
}

export interface DevicesPayload {
  /** Salida preferida y prioridad de cada canal. */
  routes: { id: string; deviceId: string | null; deviceOrder: string[] }[];
  devices: Device[];
  disabledDevices: Device[];
  missingDevices: Device[];
  defaultDeviceId: string | null;
}

export interface LevelsPayload {
  channels: Record<string, number>;
  unassigned: number;
  /** Lo que sale por la salida predeterminada (0 si está en silencio). */
  master: number;
  /** Lo que capta el micrófono (0 si está en silencio). */
  mic: number;
  /** Nivel que recibe cada app que usa un micrófono, por exe. */
  micApps: Record<string, number>;
}

export interface ChannelPatch {
  name?: string;
  icon?: string;
  color?: string;
}

/** Estado de las actualizaciones (lo manda Rust). */
export type UpdateStatus =
  | { state: "checking" }
  | { state: "upToDate"; current: string }
  /** `quiet`: se encontró al abrir Mixer, sin que el usuario lo pidiera. */
  | {
      state: "available";
      version: string;
      current: string;
      notes: string | null;
      quiet: boolean;
    }
  /** `progress` es null si no se conoce el tamaño de la descarga. */
  | { state: "downloading"; progress: number | null }
  | { state: "error"; action: "check" | "install" };

/** Pulsar para hablar, silenciar/activar, pulsar para silenciar. */
export type MicHotkeyMode = "pushToTalk" | "toggle" | "pushToMute";

/** Dónde sale el aviso en pantalla del atajo del micrófono. */
export type OsdPosition = "bottomRight" | "topCenter" | "bottomCenter";

/** Lo que muestra la ventana de avisos. */
export type OsdNotice =
  | { kind: "mic"; muted: boolean; lang?: string }
  | {
      kind: "volume";
      name: string;
      color: string;
      volume: number;
      muted: boolean;
      light: boolean;
      lang?: string;
    }
  | {
      kind: "device";
      connected: boolean;
      name: string;
      device: DeviceKind;
      /** Otros aparatos que cambiaron a la vez. */
      more: number;
      /** Nuevas salidas si el sonido cambió de sitio (vacía: ninguna). */
      sound: string[] | null;
      /** Micrófono nuevo si cambió (vacía: ninguno). */
      mic: string[] | null;
      light: boolean;
      lang?: string;
    };

/** Atajo del micrófono: código de tecla virtual de Windows + modificadores. */
export interface MicHotkey {
  key: number;
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
  mode: MicHotkeyMode;
  /** Sonido corto al silenciar y al activar. */
  sound: boolean;
}

export const api = {
  getState: () => invoke<MixerState>("get_state"),
  /** Solo lo que cambia: volumen, silencio o ambos. */
  setMaster: (patch: { volume?: number; muted?: boolean }) =>
    invoke("set_master", { volume: patch.volume ?? null, muted: patch.muted ?? null }),
  setChannelVolume: (id: string, volume: number) =>
    invoke("set_channel_volume", { id, volume }),
  setChannelMute: (id: string, muted: boolean) =>
    invoke("set_channel_mute", { id, muted }),
  setChannelDevice: (id: string, deviceId: string | null) =>
    invoke("set_channel_device", { id, deviceId }),
  assignApp: (exe: string, channelId: string | null) =>
    invoke("assign_app", { exe, channelId }),
  createChannel: (name: string, icon: string, color: string) =>
    invoke<Omit<Channel, "connected">>("create_channel", { name, icon, color }),
  setChannelKinds: (id: string, autoKinds: AppKind[]) =>
    invoke("update_channel", { id, patch: { autoKinds } }),
  updateChannel: (id: string, patch: ChannelPatch) =>
    invoke("update_channel", { id, patch }),
  deleteChannel: (id: string) => invoke("delete_channel", { id }),
  reorderChannels: (ids: string[]) => invoke("reorder_channels", { ids }),
  /** Ícono como `data:image/png;base64,...`, o null si no se pudo leer. */
  getAppIcon: (exe: string) => invoke<string | null>("get_app_icon", { exe }),
  /** Todas las apps al predeterminado y al 100 %, sin asignar. Devuelve el estado nuevo. */
  resetAudio: () => invoke<MixerState>("reset_audio"),
  /** Instala la versión que encontró la bandeja (Mixer se cierra y se reabre). */
  installUpdate: () => invoke("install_update"),
  /** Solo los ajustes que cambian (Rust los combina, aplica y guarda). */
  setSettings: (patch: Partial<Settings>) => invoke("set_settings", { patch }),
  /** Igual que "Buscar actualizaciones…" en la bandeja. */
  checkUpdates: () => invoke("check_updates"),
  dismissUpdateNotes: () => invoke("dismiss_update_notes"),
  appVersion: () => invoke<string>("app_version"),
  releaseNotes: () => invoke<UpdateNotes>("release_notes"),
  // Barra de título propia (solo actúan sobre esta ventana).
  windowMinimize: () => invoke("window_minimize"),
  windowToggleMaximize: () => invoke("window_toggle_maximize"),
  /** Cerrar = ocultar en la bandeja. */
  windowClose: () => invoke("window_close"),
  windowStartDrag: () => invoke("window_start_drag"),
  windowIsMaximized: () => invoke<boolean>("window_is_maximized"),
  /** La interfaz ya pintó: Rust muestra la ventana (al arrancar). */
  windowReady: () => invoke("window_ready"),
  // Micrófono (siempre el predeterminado de Windows).
  /** Lo hace el predeterminado de Windows; devuelve el estado nuevo. */
  /** Prioridad de micrófonos: el primero conectado es el de Windows. */
  setMicOrder: (order: string[]) => invoke<MicState>("set_mic_order", { order }),
  /** Prioridad de salidas de un canal: suena la primera conectada. */
  setChannelOrder: (id: string, order: string[]) => invoke("set_channel_order", { id, order }),
  /** Olvida un dispositivo desconectado que Mixer recordaba. */
  forgetDevice: (deviceId: string) => invoke("forget_device", { deviceId }),
  /** Habilita o deshabilita en Windows una salida o un micrófono. */
  setDeviceEnabled: (deviceId: string, enabled: boolean) =>
    invoke("set_device_enabled", { deviceId, enabled }),
  setMicVolume: (volume: number) => invoke("set_mic_volume", { volume }),
  setMicMute: (muted: boolean) => invoke("set_mic_mute", { muted }),
  setMicListen: (enabled: boolean) => invoke("set_mic_listen", { enabled }),
  /** "Mejorar voz": encender o apagar (ya instalado). */
  setVozEnabled: (enabled: boolean) => invoke("set_voz_enabled", { enabled }),
  /** "Mejorar voz": instalar en el micrófono predeterminado (pide permiso
   * de administrador a Windows; tarda unos segundos). */
  installVoz: () => invoke("install_voz"),
  getVozSettings: () => invoke<VozSettings>("get_voz_settings"),
  setVozSettings: (settings: VozSettings) => invoke("set_voz_settings", { settings }),
  /** Quitar "Mejorar voz" del micrófono (pide permiso de administrador). */
  removeVoz: () => invoke("remove_voz"),
  /** null mientras no lleguen (nadie usa el micrófono, o el efecto aún no vio el aviso). */
  getVozMeters: () => invoke<VozMeters | null>("get_voz_meters"),
  stopVozMeters: () => invoke("stop_voz_meters"),
  getSoundMeters: (deviceId: string) => invoke<VozMeters | null>("get_sound_meters", { deviceId }),
  stopSoundMeters: () => invoke("stop_sound_meters"),
  getDevicesOverview: () => invoke<DevicesOverview>("get_devices_overview"),
  getSoundSettings: (deviceId: string) => invoke<SoundSettings>("get_sound_settings", { deviceId }),
  setSoundSettings: (deviceId: string, settings: SoundSettings) =>
    invoke("set_sound_settings", { deviceId, settings }),
  getEffectsHealth: () => invoke<EffectsHealth>("get_effects_health"),
  /** Arregla todos los efectos (pide permiso de administrador una vez). */
  fixEffects: () => invoke("fix_effects"),
  dismissEffects: () => invoke("dismiss_effects"),
  getEffectSources: <S>(feature: "voice" | "sound", deviceId: string) =>
    invoke<EffectSource<S>[]>("get_effect_sources", { feature, deviceId }),
  installSound: (deviceId: string) => invoke("install_sound", { deviceId }),
  removeSound: (deviceId: string) => invoke("remove_sound", { deviceId }),
  saveSoundPreset: (name: string, bands: VozBand[]) =>
    invoke("save_sound_preset", { name, bands }),
  deleteSoundPreset: (name: string) => invoke("delete_sound_preset", { name }),
  saveVozPreset: (name: string, bands: VozBand[]) => invoke("save_voz_preset", { name, bands }),
  deleteVozPreset: (name: string) => invoke("delete_voz_preset", { name }),
  /** Canal que mueve el dial (las teclas de volumen); null = ninguno. */
  setDialChannel: (id: string | null) => invoke("set_dial_channel", { id }),
  /** Atajo del micrófono; null = ninguno. */
  setMicHotkey: (hotkey: MicHotkey | null) => invoke("set_mic_hotkey", { hotkey }),
  // Mezclador pequeño (solo desde su ventana).
  /** Ya pintó con este tamaño (px lógicos): Rust lo coloca y lo muestra. */
  miniReady: (width: number, height: number) => invoke("mini_ready", { width, height }),
  miniOpenMain: () => invoke("mini_open_main"),
  miniClose: () => invoke("mini_close"),
  /** El aviso del micrófono ya cargó (solo desde su ventana). */
  osdReady: () => invoke("osd_ready"),
};

export const events = {
  onSessions: (cb: (apps: AppInfo[]) => void): Promise<UnlistenFn> =>
    listen<AppInfo[]>("sessions-changed", (e) => cb(e.payload)),
  onDevices: (cb: (payload: DevicesPayload) => void): Promise<UnlistenFn> =>
    listen<DevicesPayload>("devices-changed", (e) => cb(e.payload)),
  onLevels: (cb: (payload: LevelsPayload) => void): Promise<UnlistenFn> =>
    listen<LevelsPayload>("levels", (e) => cb(e.payload)),
  /** El Maestro cambió (desde la bandeja, el dial, el teclado o Windows). */
  onMaster: (cb: (master: Master) => void): Promise<UnlistenFn> =>
    listen<Master>("master-changed", (e) => cb(e.payload)),
  /** La bandeja pide confirmar "Restablecer audio de Windows". */
  onConfirmReset: (cb: () => void): Promise<UnlistenFn> => listen("confirm-reset", () => cb()),
  /** La ventana se maximizó o se restauró. */
  onMaximized: (cb: (maximized: boolean) => void): Promise<UnlistenFn> =>
    listen<boolean>("window-maximized", (e) => cb(e.payload)),
  /** Los ajustes cambiaron (también desde la bandeja). */
  /** Cambió el idioma en uso ("es" o "en"). */
  onLanguage: (cb: (code: string) => void): Promise<UnlistenFn> =>
    listen<string>("language-changed", (e) => cb(e.payload)),
  onSettings: (cb: (settings: Settings) => void): Promise<UnlistenFn> =>
    listen<Settings>("settings-changed", (e) => cb(e.payload)),
  /** "Configuración…" en la bandeja. */
  onOpenSettings: (cb: () => void): Promise<UnlistenFn> => listen("open-settings", () => cb()),
  /** El dial movió un canal. */
  onChannel: (
    cb: (change: { id: string; volume: number; muted: boolean }) => void,
  ): Promise<UnlistenFn> =>
    listen<{ id: string; volume: number; muted: boolean }>("channel-changed", (e) =>
      cb(e.payload),
    ),
  /** Cambió el micrófono (dispositivo, volumen desde Windows, apps que lo usan…). */
  onMic: (cb: (mic: MicState) => void): Promise<UnlistenFn> =>
    listen<MicState>("mic-changed", (e) => cb(e.payload)),
  /** Mostrar el aviso del micrófono (solo su ventana). */
  onOsdShow: (cb: (notice: OsdNotice) => void): Promise<UnlistenFn> =>
    listen<OsdNotice>("osd-show", (e) => cb(e.payload)),
  /** El mezclador pequeño se va a mostrar otra vez: ponerse al día. */
  onMiniOpen: (cb: () => void): Promise<UnlistenFn> => listen("mini-open", () => cb()),
  /** Progreso de "Buscar actualizaciones…" (desde la bandeja). */
  onUpdateStatus: (cb: (status: UpdateStatus) => void): Promise<UnlistenFn> =>
    listen<UpdateStatus>("update-status", (e) => cb(e.payload)),
};
