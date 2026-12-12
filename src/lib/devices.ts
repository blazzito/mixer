// Presentación de los dispositivos: ícono según el tipo y nombre corto.
import type { Device, DeviceKind } from "./api";
import type { IconName } from "./icons";

const KIND_ICONS: Record<DeviceKind, IconName> = {
  headphones: "headphones",
  speakers: "speaker",
  display: "monitor",
  digital: "speaker",
  microphone: "mic",
  other: "speaker",
};

export function deviceIcon(device: Device | undefined): IconName {
  return device ? KIND_ICONS[device.kind] : "speaker";
}

export function deviceKindIcon(kind: DeviceKind): IconName {
  return KIND_ICONS[kind];
}

/** Paréntesis final que solo nombra el driver o el chip, no el aparato. */
const DRIVER = /high definition audio|realtek|nvidia|amd|intel|audio device|usb audio|virtual|for audiorelay|sst|smart sound/i;

/**
 * "DGVIEW304 (NVIDIA High Definition Audio)" -> "DGVIEW304". Si el paréntesis
 * dice qué aparato es ("Auriculares (ROG PELTA)"), se deja tal cual.
 */
export function shortDeviceName(name: string): string {
  const match = /^(.+?)\s*\(([^()]*(?:\([^()]*\))?[^()]*)\)\s*$/.exec(name);
  if (!match) return name;
  const [, outer, inner] = match;
  return outer && inner && DRIVER.test(inner) ? outer : name;
}
