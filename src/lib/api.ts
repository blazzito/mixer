// Llamadas a los comandos de Rust y suscripción a sus eventos.
// Toda la validación la hace Rust; aquí solo se tipan los datos.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface Master {
  volume: number;
  muted: boolean;
}

export interface Channel {
  id: string;
  name: string;
  icon: string;
  color: string;
  deviceId: string | null;
  volume: number;
  muted: boolean;
  /** false si tiene un dispositivo guardado que no está conectado. */
  connected: boolean;
}

export type DeviceKind = "headphones" | "speakers" | "display" | "digital" | "other";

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

export interface Settings {
  startWithWindows: boolean;
  startMinimized: boolean;
}

export interface MixerState {
  master: Master;
  channels: Channel[];
  devices: Device[];
  defaultDeviceId: string | null;
  apps: AppInfo[];
  settings: Settings;
  policyAvailable: boolean;
  warnings: string[];
}

export interface DevicesPayload {
  devices: Device[];
  defaultDeviceId: string | null;
}

export interface LevelsPayload {
  channels: Record<string, number>;
  unassigned: number;
}

export interface ChannelPatch {
  name?: string;
  icon?: string;
  color?: string;
}

/** Estado de "Buscar actualizaciones…" (lo manda Rust). */
export type UpdateStatus =
  | { state: "checking" }
  | { state: "upToDate"; current: string }
  | { state: "available"; version: string; current: string; notes: string | null }
  /** `progress` es null si no se conoce el tamaño de la descarga. */
  | { state: "downloading"; progress: number | null }
  | { state: "error"; action: "check" | "install" };

export const api = {
  getState: () => invoke<MixerState>("get_state"),
  setMaster: (volume: number, muted: boolean) =>
    invoke("set_master", { volume, muted }),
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
};

export const events = {
  onSessions: (cb: (apps: AppInfo[]) => void): Promise<UnlistenFn> =>
    listen<AppInfo[]>("sessions-changed", (e) => cb(e.payload)),
  onDevices: (cb: (payload: DevicesPayload) => void): Promise<UnlistenFn> =>
    listen<DevicesPayload>("devices-changed", (e) => cb(e.payload)),
  onLevels: (cb: (payload: LevelsPayload) => void): Promise<UnlistenFn> =>
    listen<LevelsPayload>("levels", (e) => cb(e.payload)),
  /** El Maestro cambió (p. ej. "Silenciar todo" en la bandeja). */
  onMaster: (cb: (master: Master) => void): Promise<UnlistenFn> =>
    listen<Master>("master-changed", (e) => cb(e.payload)),
  /** La bandeja pide confirmar "Restablecer audio de Windows". */
  onConfirmReset: (cb: () => void): Promise<UnlistenFn> => listen("confirm-reset", () => cb()),
  /** Progreso de "Buscar actualizaciones…" (desde la bandeja). */
  onUpdateStatus: (cb: (status: UpdateStatus) => void): Promise<UnlistenFn> =>
    listen<UpdateStatus>("update-status", (e) => cb(e.payload)),
};
