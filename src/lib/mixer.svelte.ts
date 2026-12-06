// Estado de la interfaz. La fuente de verdad es Rust: aquí se guarda una copia
// que se actualiza con los eventos del motor y, al mover un control, se cambia
// al momento (optimista) y luego se manda a Rust. Si Rust rechaza el cambio,
// se muestra el error y se vuelve a pedir el estado completo.

import type { UnlistenFn } from "@tauri-apps/api/event";
import { api, events, type AppInfo, type Channel, type Device, type MixerState } from "./api";

/** Zona "Sin asignar" de la columna Maestro (no choca con ids de canal). */
export const UNASSIGNED = ":sin-asignar";

const ERROR_VISIBLE_MS = 5000;

type Call = () => Promise<unknown>;

class Mixer {
  data = $state<MixerState | null>(null);
  /** Nivel pico (0..1) por id de canal y de las apps sin asignar. */
  levels = $state<{ channels: Record<string, number>; unassigned: number }>({
    channels: {},
    unassigned: 0,
  });
  /** Error de carga inicial: sin estado no hay nada que mostrar. */
  loadError = $state<string | null>(null);
  /** Último error de una acción (se oculta solo). */
  error = $state<string | null>(null);
  icons = $state<Record<string, string | null>>({});

  #unlisten: UnlistenFn[] = [];
  #slots = new Map<string, { next: Call | null }>();
  #iconsRequested = new Set<string>();
  #errorTimer: ReturnType<typeof setTimeout> | undefined;
  /** Asignaciones enviadas a Rust y aún sin respuesta: un `sessions-changed`
   * que llegue antes no debe deshacerlas en pantalla. */
  #pendingAssign = new Map<string, string | null>();
  /** Tras un error se pide el estado real, pero solo cuando no queda nada en
   * curso (si no, pisaría lo que el usuario está moviendo). */
  #resyncWanted = false;
  #stateSeq = 0;
  #dismissed = new Set<string>();

  async start(): Promise<void> {
    try {
      // Escuchar antes de pedir el estado: así no se pierde ningún cambio.
      this.#unlisten = await Promise.all([
        events.onSessions((apps) => {
          if (this.data) this.data.apps = this.#withPendingAssigns(apps);
        }),
        events.onDevices(({ devices, defaultDeviceId }) => {
          if (!this.data) return;
          this.data.devices = devices;
          this.data.defaultDeviceId = defaultDeviceId;
        }),
        events.onLevels((payload) => {
          this.levels = payload;
        }),
      ]);
      await this.#loadState();
    } catch (e) {
      this.loadError = String(e);
    }
  }

  stop(): void {
    for (const unlisten of this.#unlisten) unlisten();
    this.#unlisten = [];
  }

  // --- Consultas -------------------------------------------------------------

  appsIn(channelId: string | null): AppInfo[] {
    return (this.data?.apps ?? []).filter(
      (app) => app.channelId === channelId && (channelId !== null || app.running),
    );
  }

  /** El dispositivo guardado del canal, si sigue conectado. */
  deviceOf(channel: Channel): Device | undefined {
    const id = channel.deviceId?.toLowerCase();
    return id === undefined ? undefined : this.data?.devices.find((d) => d.id.toLowerCase() === id);
  }

  isDisconnected(channel: Channel): boolean {
    return channel.deviceId !== null && this.deviceOf(channel) === undefined;
  }

  defaultDeviceName(): string | null {
    const id = this.data?.defaultDeviceId?.toLowerCase();
    return this.data?.devices.find((d) => d.id.toLowerCase() === id)?.name ?? null;
  }

  // --- Acciones --------------------------------------------------------------

  setMasterVolume(volume: number): void {
    if (!this.data) return;
    this.data.master.volume = volume;
    this.#sendMaster();
  }

  toggleMasterMute(): void {
    if (!this.data) return;
    this.data.master.muted = !this.data.master.muted;
    this.#sendMaster();
  }

  setChannelVolume(id: string, volume: number): void {
    const channel = this.#channel(id);
    if (!channel) return;
    channel.volume = volume;
    this.#send(`volume:${id}`, () => api.setChannelVolume(id, this.#channel(id)?.volume ?? volume));
  }

  toggleChannelMute(id: string): void {
    const channel = this.#channel(id);
    if (!channel) return;
    channel.muted = !channel.muted;
    const muted = channel.muted;
    this.#send(`mute:${id}`, () => api.setChannelMute(id, this.#channel(id)?.muted ?? muted));
  }

  setChannelDevice(id: string, deviceId: string | null): void {
    const channel = this.#channel(id);
    if (!channel) return;
    channel.deviceId = deviceId;
    this.#send(`device:${id}`, () => api.setChannelDevice(id, deviceId));
  }

  /** Mueve una app a un canal (o a "Sin asignar" con `null`). Devuelve
   * `false` si no había nada que mover. */
  assignApp(exe: string, channelId: string | null): boolean {
    const app = this.data?.apps.find((a) => a.exe === exe);
    if (!app || app.channelId === channelId) return false;
    app.channelId = channelId;
    this.#pendingAssign.set(exe, channelId);
    this.#send(`assign:${exe}`, () => api.assignApp(exe, channelId));
    return true;
  }

  /** Pide el ícono de una app una vez. Si no hay y la app está cerrada, se
   * reintenta cuando abra (Rust aún no conoce la ruta de su .exe). */
  loadIcon(exe: string, running: boolean): void {
    if (this.#iconsRequested.has(exe)) return;
    this.#iconsRequested.add(exe);
    api
      .getAppIcon(exe)
      .then((icon) => {
        if (icon === null && !running) {
          this.#iconsRequested.delete(exe);
          return;
        }
        this.icons[exe] = icon;
      })
      .catch(() => this.#iconsRequested.delete(exe));
  }

  dismissError(): void {
    this.error = null;
    clearTimeout(this.#errorTimer);
  }

  dismissWarning(index: number): void {
    const removed = this.data?.warnings.splice(index, 1) ?? [];
    for (const warning of removed) this.#dismissed.add(warning);
  }

  // --- Interno ---------------------------------------------------------------

  #channel(id: string): Channel | undefined {
    return this.data?.channels.find((c) => c.id === id);
  }

  #sendMaster(): void {
    this.#send("master", () => {
      const master = this.data?.master;
      return master ? api.setMaster(master.volume, master.muted) : Promise.resolve();
    });
  }

  /** Una llamada en curso por clave; si llegan más mientras tanto, solo se
   * manda la última. Así arrastrar un slider no encola cientos de peticiones. */
  #send(key: string, call: Call): void {
    const slot = this.#slots.get(key);
    if (slot) {
      slot.next = call;
      return;
    }
    const mine: { next: Call | null } = { next: null };
    this.#slots.set(key, mine);
    void (async () => {
      let current: Call | null = call;
      while (current) {
        mine.next = null;
        try {
          await current();
        } catch (e) {
          this.#fail(e);
        }
        current = mine.next;
      }
      this.#slots.delete(key);
      if (key.startsWith("assign:")) this.#pendingAssign.delete(key.slice("assign:".length));
      if (this.#slots.size === 0 && this.#resyncWanted) {
        this.#resyncWanted = false;
        this.#loadState().catch(() => {});
      }
    })();
  }

  /** Pide el estado completo; una respuesta más vieja que otra ya pedida se descarta. */
  async #loadState(): Promise<void> {
    const seq = ++this.#stateSeq;
    const data = await api.getState();
    if (seq !== this.#stateSeq) return;
    data.warnings = data.warnings.filter((w) => !this.#dismissed.has(w));
    data.apps = this.#withPendingAssigns(data.apps);
    this.data = data;
  }

  #withPendingAssigns(apps: AppInfo[]): AppInfo[] {
    for (const app of apps) {
      const pending = this.#pendingAssign.get(app.exe);
      if (pending !== undefined) app.channelId = pending;
    }
    return apps;
  }

  #fail(e: unknown): void {
    this.error = String(e);
    clearTimeout(this.#errorTimer);
    this.#errorTimer = setTimeout(() => (this.error = null), ERROR_VISIBLE_MS);
    // Volver al estado real de Rust cuando termine lo que está en curso
    // (`#send` lo hace al vaciarse la cola; esta llamada aún ocupa su clave).
    this.#resyncWanted = true;
  }
}

export const mixer = new Mixer();
