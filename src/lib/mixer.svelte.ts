// Estado de la interfaz. La fuente de verdad es Rust: aquí se guarda una copia
// que se actualiza con los eventos del motor y, al mover un control, se cambia
// al momento (optimista) y luego se manda a Rust. Si Rust rechaza el cambio,
// se muestra el error y se vuelve a pedir el estado completo.

import { setLanguage, tr } from "./i18n.svelte";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { SvelteSet } from "svelte/reactivity";
import {
  api,
  events,
  type AppInfo,
  type Channel,
  type AppKind,
  type ChannelPatch,
  type Device,
  type EffectsHealth,
  type LevelsPayload,
  type Master,
  type MicHotkey,
  type MicState,
  type MixerState,
  type Settings,
  type VozBand,
} from "./api";
import { CHANNEL_ICONS } from "./icons";

/** Zona "Sin asignar" de la columna Maestro (no choca con ids de canal). */
export const UNASSIGNED = ":sin-asignar";

const ERROR_VISIBLE_MS = 5000;

/** Igual que en Rust (state.rs). */
export const MAX_CHANNELS = 12;
export const MAX_CHANNEL_NAME = 32;

/** Colores que se ofrecen al crear o editar un canal. */
export const PALETTE = [
  "#2dd4a8",
  "#3aa8f5",
  "#f0478f",
  "#f5a524",
  "#a78bfa",
  "#f97316",
  "#22c55e",
  "#eab308",
  "#ef4444",
  "#06b6d4",
  "#ec4899",
  "#84cc16",
] as const;

type Call = () => Promise<unknown>;

/** Los valores de `from` para las claves que trae `keys`. */
function pick<T extends object>(from: T, keys: Partial<T>): Partial<T> {
  const out: Partial<T> = {};
  for (const key of Object.keys(keys) as (keyof T)[]) out[key] = from[key];
  return out;
}

class Mixer {
  data = $state<MixerState | null>(null);
  /** Nivel pico (0..1) por id de canal, de las apps sin asignar y del micrófono. */
  levels = $state<LevelsPayload>({
    channels: {},
    unassigned: 0,
    master: 0,
    mic: 0,
    micApps: {},
  });
  /** Error de carga inicial: sin estado no hay nada que mostrar. */
  loadError = $state<string | null>(null);
  /** Último error de una acción (se oculta solo). */
  error = $state<string | null>(null);
  icons = $state<Record<string, string | null>>({});
  /** Apps que han sonado (o que el usuario soltó en "Sin asignar") desde que
   * se abrió Mixer. Las demás sin asignar se esconden tras "+N en silencio". */
  heard = new SvelteSet<string>();
  showSilent = $state(false);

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
  #settingsSeq = 0;
  /** Último estado del Maestro que mandó Rust (se aplica al terminar un cambio). */
  #lastMaster: Master | null = null;
  /** Cuántos avisos del Maestro han llegado (para saber si uno es posterior a un envío). */
  #masterEvents = 0;
  #dismissed = new Set<string>();
  #chain: Promise<void> = Promise.resolve();
  #busy = 0;

  async start(): Promise<void> {
    try {
      // Escuchar antes de pedir el estado: así no se pierde ningún cambio.
      this.#unlisten = await Promise.all([
        events.onSessions((apps) => {
          if (this.data) this.data.apps = this.#withPendingAssigns(apps);
          this.#noteHeard(apps);
        }),
        events.onDevices(({ devices, disabledDevices, missingDevices, defaultDeviceId, routes }) => {
          if (!this.data) return;
          for (const route of routes) {
            const channel = this.#channel(route.id);
            // Lo que se esté cambiando aquí manda.
            if (!channel || this.#slots.has(`device:${route.id}`)) continue;
            channel.deviceId = route.deviceId;
            channel.deviceOrder = route.deviceOrder;
          }
          this.data.devices = devices;
          this.data.disabledDevices = disabledDevices;
          this.data.missingDevices = missingDevices;
          this.data.defaultDeviceId = defaultDeviceId;
          this.#checkEffectsSoon();
        }),
        events.onLevels((payload) => {
          this.levels = payload;
        }),
        events.onMaster((master) => {
          // El campo que se está cambiando desde aquí manda; el otro (p. ej.
          // la tecla de silencio durante un arrastre) se acepta. Al terminar
          // el cambio en curso se aplica el último aviso (`#send`).
          this.#lastMaster = master;
          this.#masterEvents++;
          if (this.data) this.data.master = this.#withPendingMaster(master);
        }),
        events.onConfirmReset(() => {
          this.confirmingReset = true;
        }),
        events.onSettings((settings) => {
          if (this.data) this.data.settings = settings;
        }),
        events.onLanguage((code) => {
          setLanguage(code);
          if (this.data) this.data.language = code === "en" ? "en" : "es";
        }),
        events.onOpenSettings(() => {
          this.settingsOpen = true;
        }),
        events.onChannel(({ id, volume, muted }) => {
          // Lo que se esté moviendo aquí con el mouse manda.
          const channel = this.#channel(id);
          if (!channel) return;
          if (!this.#slots.has(`volume:${id}`)) channel.volume = volume;
          if (!this.#slots.has(`mute:${id}`)) channel.muted = muted;
        }),
        events.onMic((mic) => {
          const known = this.data?.mic.devices.map((d) => d.id).join();
          if (this.data) this.data.mic = this.#withPendingMic(mic);
          if (known !== mic.devices.map((d) => d.id).join()) this.#checkEffectsSoon();
        }),
      ]);
      await this.#loadState();
      void this.checkEffects();
    } catch (e) {
      this.loadError = String(e);
    }
  }

  // --- Salud de los efectos -----------------------------------------------------

  effects = $state<EffectsHealth | null>(null);
  effectsFixing = $state(false);
  #effectsTimer: ReturnType<typeof setTimeout> | undefined;

  /** Hay algo que arreglar y el aviso no se ha descartado. */
  get effectsNotice(): boolean {
    const health = this.effects;
    return health !== null && !health.dismissed && (health.outdated || health.lost.length > 0);
  }

  async checkEffects(): Promise<void> {
    // Mientras el instalador trabaja, lo que se ve está a medias.
    if (this.effectsFixing || this.vozInstalling || this.vozRemoving) return;
    const health = await api.getEffectsHealth().catch(() => null);
    if (!this.effectsFixing) this.effects = health;
  }

  /** Al conectar algo Windows tarda un momento en dejarlo todo en su sitio. */
  #checkEffectsSoon(): void {
    clearTimeout(this.#effectsTimer);
    this.#effectsTimer = setTimeout(() => void this.checkEffects(), 4000);
  }

  async fixEffects(): Promise<void> {
    if (this.effectsFixing) return;
    this.effectsFixing = true;
    try {
      await api.fixEffects();
    } catch (e) {
      this.#fail(e);
    } finally {
      this.effectsFixing = false;
      await this.checkEffects();
    }
  }

  async dismissEffects(): Promise<void> {
    if (this.effects) this.effects.dismissed = true;
    await api.dismissEffects().catch((e) => this.#fail(e));
  }

  /** Cambia el atajo del micrófono. Lanza el error de Rust (p. ej. otra app
   * ya usa esa combinación) para mostrarlo junto al atajo. */
  async setMicHotkey(hotkey: MicHotkey | null): Promise<void> {
    await this.#serial(() => api.setMicHotkey(hotkey));
    await this.#loadState();
  }

  /** Guarda un preajuste propio del ecualizador de "Mejorar voz". */
  async saveVozPreset(name: string, bands: VozBand[]): Promise<void> {
    await this.#serial(() => api.saveVozPreset(name, bands));
    await this.#loadState();
  }

  async deleteVozPreset(name: string): Promise<void> {
    await this.#serial(() => api.deleteVozPreset(name));
    await this.#loadState();
  }

  async saveSoundPreset(name: string, bands: VozBand[]): Promise<void> {
    await this.#serial(() => api.saveSoundPreset(name, bands));
    await this.#loadState();
  }

  async deleteSoundPreset(name: string): Promise<void> {
    await this.#serial(() => api.deleteSoundPreset(name));
    await this.#loadState();
  }

  /** Vuelve a pedir el estado completo (el mezclador pequeño, al abrirse). */
  refresh(): Promise<void> {
    return this.#loadState();
  }

  stop(): void {
    for (const unlisten of this.#unlisten) unlisten();
    this.#unlisten = [];
  }

  // --- Consultas -------------------------------------------------------------

  /** Primero las que suenan, luego las abiertas y al final las apagadas;
   * dentro de cada grupo se conserva el orden de Rust (por nombre). */
  appsIn(channelId: string | null): AppInfo[] {
    const rank = (app: AppInfo): number => (app.active ? 0 : app.running ? 1 : 2);
    return (this.data?.apps ?? [])
      .filter(
        (app) =>
          app.channelId === channelId && (channelId !== null || app.running),
      )
      .sort((a, b) => rank(a) - rank(b));
  }

  /** Canales con la sección "Apagadas" desplegada. */
  showOff = new SvelteSet<string>();

  toggleOff(channelId: string): void {
    if (!this.showOff.delete(channelId)) this.showOff.add(channelId);
  }

  /** "Sin asignar" dividido: las que se muestran y las que están en silencio
   * (abiertas, pero sin haber sonado desde que se abrió Mixer). */
  unassigned(): { shown: AppInfo[]; silent: AppInfo[] } {
    const all = this.appsIn(null);
    if (this.showSilent) return { shown: all, silent: [] };
    const shown: AppInfo[] = [];
    const silent: AppInfo[] = [];
    for (const app of all) {
      (app.active || this.heard.has(app.exe) ? shown : silent).push(app);
    }
    return { shown, silent };
  }

  /** El dispositivo guardado del canal, si sigue conectado. */
  /** Salida por la que suena el canal ahora: la primera conectada de su
   * prioridad (undefined si sigue al predeterminado de Windows). */
  deviceOf(channel: Channel): Device | undefined {
    if (channel.deviceId === null) return undefined;
    const active = this.data?.devices ?? [];
    return this.rankedDevices(channel).find((d) => active.some((a) => a.id === d.id));
  }

  /** La salida preferida del canal no está conectada (suena por otra). */
  isDisconnected(channel: Channel): boolean {
    const id = channel.deviceId?.toLowerCase();
    return id !== undefined && !(this.data?.devices ?? []).some((d) => d.id.toLowerCase() === id);
  }

  /** Salidas de un canal, o micrófonos (`null`), por prioridad: conectados y
   * recordados. Los que no se han ordenado van detrás, empezando por el
   * predeterminado de Windows (igual que `desired_output` en Rust). */
  rankedDevices(channel: Channel | null): Device[] {
    const holder = channel ? this.data : this.data?.mic;
    if (!holder) return [];
    const order = (channel ?? this.data!.mic).deviceOrder.map((id) => id.toLowerCase());
    const fallback = holder.defaultDeviceId?.toLowerCase();
    const rank = (d: Device): number => {
      const id = d.id.toLowerCase();
      const at = order.indexOf(id);
      return at >= 0 ? at : id === fallback ? order.length : order.length + 1;
    };
    return [...holder.devices, ...holder.missingDevices]
      .map((device, i) => ({ device, i, rank: rank(device) }))
      .sort((a, b) => a.rank - b.rank || a.i - b.i)
      .map((x) => x.device);
  }

  /** Nueva prioridad: `visible` son los ids de la lista en su orden nuevo.
   * Los deshabilitados no se ven, pero conservan su lugar. */
  setDeviceOrder(channel: Channel | null, visible: string[]): void {
    const holder = channel ? this.data : this.data?.mic;
    if (!this.data || !holder || visible.length === 0) return;
    const shown = new Set(visible);
    const off = new Map(holder.disabledDevices.map((d) => [d.id.toLowerCase(), d.id]));
    const queue = [...visible];
    const order: string[] = [];
    for (const id of (channel ?? this.data.mic).deviceOrder) {
      const hidden = off.get(id.toLowerCase());
      // Nunca el primero: ese es el que el usuario ve arriba.
      if (hidden !== undefined && !shown.has(hidden) && order.length > 0) order.push(hidden);
      else if (queue.length) order.push(queue.shift()!);
    }
    order.push(...queue);
    if (channel) {
      const target = this.#channel(channel.id);
      if (!target) return;
      target.deviceOrder = order;
      target.deviceId = order[0];
      this.#send(`device:${channel.id}`, () =>
        this.#ifChannel(channel.id, () => api.setChannelOrder(channel.id, order)),
      );
      return;
    }
    const mic = this.data.mic;
    mic.deviceOrder = order;
    mic.defaultDeviceId =
      this.rankedDevices(null).find((d) => mic.devices.some((a) => a.id === d.id))?.id ??
      mic.defaultDeviceId;
    this.#send("mic:device", async () => {
      const next = await api.setMicOrder(order);
      // La clave de este cambio sigue ocupada: se conserva lo optimista.
      if (this.data) this.data.mic = this.#withPendingMic(next);
    });
  }

  /** Elegir un dispositivo = ponerlo el primero. */
  preferDevice(channel: Channel | null, deviceId: string): void {
    const rest = this.rankedDevices(channel).map((d) => d.id);
    this.setDeviceOrder(channel, [deviceId, ...rest.filter((id) => id !== deviceId)]);
  }

  /** La salida recordada del canal, si está desconectada. */
  missingDeviceOf(channel: Channel): Device | undefined {
    const id = channel.deviceId?.toLowerCase();
    return id === undefined
      ? undefined
      : this.data?.missingDevices.find((d) => d.id.toLowerCase() === id);
  }

  /** Olvida un dispositivo desconectado (salida o micrófono). */
  forgetDevice(deviceId: string, mic: boolean): void {
    const holder = mic ? this.data?.mic : this.data;
    if (!holder) return;
    holder.missingDevices = holder.missingDevices.filter((d) => d.id !== deviceId);
    this.#send(`forget:${deviceId}`, () => api.forgetDevice(deviceId));
  }

  /** La salida del canal está deshabilitada en Windows (no desconectada). */
  isDeviceDisabled(channel: Channel): boolean {
    const id = channel.deviceId?.toLowerCase();
    return (
      id !== undefined &&
      (this.data?.disabledDevices ?? []).some((d) => d.id.toLowerCase() === id)
    );
  }

  /** Habilita o deshabilita en Windows una salida (`mic = false`) o un
   * micrófono. Se mueve ya de lista; los avisos de Windows confirman. */
  setDeviceEnabled(deviceId: string, enabled: boolean, mic: boolean): void {
    const holder = mic ? this.data?.mic : this.data;
    if (!holder) return;
    const [from, to] = enabled
      ? [holder.disabledDevices, holder.devices]
      : [holder.devices, holder.disabledDevices];
    const index = from.findIndex((d) => d.id === deviceId);
    if (index < 0) return;
    const [device] = from.splice(index, 1);
    if (device) to.push(device);
    this.#send(`enable:${deviceId}`, () => api.setDeviceEnabled(deviceId, enabled));
  }

  defaultDeviceName(): string | null {
    const id = this.data?.defaultDeviceId?.toLowerCase();
    return (
      this.data?.devices.find((d) => d.id.toLowerCase() === id)?.name ?? null
    );
  }

  // --- Acciones --------------------------------------------------------------

  setMasterVolume(volume: number): void {
    if (!this.data || this.data.master.volume === null) return;
    this.data.master.volume = volume;
    this.#send("master:volume", () => {
      const current = this.data?.master.volume;
      return current == null ? Promise.resolve() : api.setMaster({ volume: current });
    });
  }

  toggleMasterMute(): void {
    if (!this.data || this.data.master.volume === null) return;
    this.data.master.muted = !this.data.master.muted;
    this.#send("master:mute", () => {
      const muted = this.data?.master.muted;
      return muted === undefined ? Promise.resolve() : api.setMaster({ muted });
    });
  }

  setChannelVolume(id: string, volume: number): void {
    const channel = this.#channel(id);
    if (!channel) return;
    channel.volume = volume;
    this.#send(`volume:${id}`, () =>
      this.#ifChannel(id, (c) => api.setChannelVolume(id, c.volume)),
    );
  }

  toggleChannelMute(id: string): void {
    const channel = this.#channel(id);
    if (!channel) return;
    channel.muted = !channel.muted;
    this.#send(`mute:${id}`, () =>
      this.#ifChannel(id, (c) => api.setChannelMute(id, c.muted)),
    );
  }

  setChannelDevice(id: string, deviceId: string | null): void {
    const channel = this.#channel(id);
    if (!channel) return;
    channel.deviceId = deviceId;
    this.#send(`device:${id}`, () =>
      this.#ifChannel(id, () => api.setChannelDevice(id, deviceId)),
    );
  }

  /** Marca el canal que mueve el dial, o ninguno (`null`). */
  setDialChannel(id: string | null): void {
    if (!this.data) return;
    this.data.dialChannelId = id;
    this.#send("dial", () => api.setDialChannel(this.data?.dialChannelId ?? null));
  }

  // --- Micrófono (siempre el predeterminado de Windows) ------------------------

  setMicVolume(volume: number): void {
    const mic = this.data?.mic;
    if (!mic || mic.volume === null) return;
    mic.volume = volume;
    this.#send("mic:volume", () => api.setMicVolume(this.data?.mic.volume ?? volume));
  }

  toggleMicMute(): void {
    const mic = this.data?.mic;
    if (!mic || mic.volume === null) return;
    mic.muted = !mic.muted;
    this.#send("mic:mute", () => api.setMicMute(this.data?.mic.muted ?? mic.muted));
  }

  toggleMicListen(): void {
    const mic = this.data?.mic;
    if (!mic || mic.defaultDeviceId === null) return;
    mic.listen = !mic.listen;
    this.#send("mic:listen", () => api.setMicListen(this.data?.mic.listen ?? mic.listen));
  }

  /** Pidió instalar "Mejorar voz": se muestra la confirmación. */
  confirmingVozInstall = $state(false);
  /** El instalador de "Mejorar voz" está trabajando. */
  vozInstalling = $state(false);

  toggleVoz(): void {
    const voz = this.data?.mic.voz;
    if (!voz || this.vozInstalling) return;
    if (voz.state === "notInstalled") {
      this.confirmingVozInstall = true;
      return;
    }
    if (voz.state !== "on" && voz.state !== "off") return;
    voz.state = voz.state === "on" ? "off" : "on";
    this.#send("mic:voz", () => api.setVozEnabled(this.data?.mic.voz?.state === "on"));
  }

  /** Panel de "Mejorar voz" abierto (tuerca de la tarjeta). */
  vozPanelOpen = $state(false);
  /** Modo Avanzado del panel (se recuerda mientras Mixer está abierto). */
  vozAdvanced = $state(false);
  /** Quitando "Mejorar voz" del micrófono. */
  vozRemoving = $state(false);

  /** Quita "Mejorar voz" del micrófono (Windows pide permiso). Devuelve si
   * se quitó. */
  async removeVoz(): Promise<boolean> {
    if (this.vozRemoving || this.vozInstalling) return false;
    this.vozRemoving = true;
    try {
      await api.removeVoz();
      return true;
    } catch (e) {
      this.#fail(e);
      return false;
    } finally {
      this.vozRemoving = false;
      this.#checkEffectsSoon();
    }
  }

  async installVoz(): Promise<void> {
    this.confirmingVozInstall = false;
    if (this.vozInstalling) return;
    this.vozInstalling = true;
    try {
      await api.installVoz();
    } catch (e) {
      this.#fail(e);
    } finally {
      this.vozInstalling = false;
      this.#checkEffectsSoon();
    }
  }

  setMicDevice(deviceId: string): void {
    this.preferDevice(null, deviceId);
  }

  /** Mueve una app a un canal (o a "Sin asignar" con `null`). Devuelve
   * `false` si no había nada que mover. */
  assignApp(exe: string, channelId: string | null): boolean {
    const app = this.data?.apps.find((a) => a.exe === exe);
    if (!app || app.channelId === channelId) return false;
    app.channelId = channelId;
    if (channelId === null) this.heard.add(exe);
    this.#pendingAssign.set(exe, channelId);
    this.#send(`assign:${exe}`, () => api.assignApp(exe, channelId));
    return true;
  }

  // --- Canales ---------------------------------------------------------------

  /** La bandeja pidió "Restablecer audio de Windows": se muestra la confirmación. */
  confirmingReset = $state(false);

  /** Configuración abierta (botón de engranaje o la bandeja). */
  settingsOpen = $state(false);

  /** Cambia un ajuste: al momento en pantalla; si Rust lo rechaza (p. ej. no
   * pudo escribir el inicio con Windows), vuelve al valor anterior. */
  async updateSettings(patch: Partial<Settings>): Promise<void> {
    if (!this.data) return;
    // Se manda solo lo que cambia: Rust lo combina con lo vigente, así no se
    // pisa un cambio hecho a la vez desde la bandeja.
    const previous = { ...this.data.settings };
    const seq = ++this.#settingsSeq;
    this.data.settings = { ...previous, ...patch };
    try {
      await api.setSettings(patch);
    } catch (e) {
      // Solo si no hubo otro cambio después de este.
      if (this.data && seq === this.#settingsSeq) {
        this.data.settings = { ...this.data.settings, ...pick(previous, patch) };
      }
      this.#fail(e);
    }
  }

  /** Las notas de la versión nueva ya se leyeron. */
  dismissUpdateNotes(): void {
    if (this.data) this.data.updateNotes = null;
    api.dismissUpdateNotes().catch((e: unknown) => this.#fail(e));
  }

  async resetAudio(): Promise<void> {
    this.confirmingReset = false;
    try {
      // Las que estaban en canales vuelven a "Sin asignar" y deben verse.
      for (const app of this.data?.apps ?? []) {
        if (app.channelId !== null) this.heard.add(app.exe);
      }
      const data = await this.#serial(() => api.resetAudio());
      ++this.#stateSeq; // descarta recargas más viejas
      data.warnings = data.warnings.filter((w) => !this.#dismissed.has(w));
      this.data = data;
    } catch (e) {
      this.#fail(e);
    }
  }

  /** Hay una creación en curso ("+ Añadir" se desactiva mientras tanto). */
  creating = $state(false);

  canAddChannel(): boolean {
    return (this.data?.channels.length ?? MAX_CHANNELS) < MAX_CHANNELS;
  }

  /** Crea un canal con nombre, color e ícono libres. Devuelve su id. */
  async createChannel(): Promise<string | null> {
    const channels = this.data?.channels ?? [];
    const names = new Set(channels.map((c) => c.name.toLowerCase()));
    const base = tr("Canal", "Channel");
    let n = channels.length + 1;
    while (names.has(`${base.toLowerCase()} ${n}`)) n++;
    const color =
      PALETTE.find((c) => !channels.some((ch) => ch.color === c)) ?? PALETTE[0];
    const icon =
      CHANNEL_ICONS.find((i) => !channels.some((ch) => ch.icon === i)) ??
      CHANNEL_ICONS[0];
    if (this.creating || !this.canAddChannel()) return null;
    this.creating = true;
    try {
      // Se añade dentro de la cola: un reordenamiento posterior ya lo incluye.
      return await this.#serial(async () => {
        const created = await api.createChannel(`${base} ${n}`, icon, color);
        if (!this.#channel(created.id)) {
          this.data?.channels.push({ ...created, connected: true });
        }
        return created.id;
      });
    } catch (e) {
      this.#fail(e);
      return null;
    } finally {
      this.creating = false;
    }
  }

  updateChannel(id: string, patch: ChannelPatch): void {
    const channel = this.#channel(id);
    if (!channel) return;
    Object.assign(channel, patch);
    // Clave por campo: cambiar el color no espera a que termine el nombre.
    for (const field of Object.keys(patch) as (keyof ChannelPatch)[]) {
      this.#send(`${field}:${id}`, () =>
        this.#ifChannel(id, (c) => api.updateChannel(id, { [field]: c[field] })),
      );
    }
  }

  /** Tipos de app que el canal recibe solo. Cada tipo va a un solo canal:
   * se quita de los otros. Puede asignar apps que ya suenan, así que luego
   * se pide el estado completo. */
  async setChannelKinds(id: string, kinds: AppKind[]): Promise<void> {
    if (!this.data) return;
    for (const channel of this.data.channels) {
      channel.autoKinds =
        channel.id === id ? kinds : channel.autoKinds.filter((k) => !kinds.includes(k));
    }
    try {
      await this.#serial(() => api.setChannelKinds(id, kinds));
    } catch (e) {
      this.#fail(e);
    }
    await this.#loadState();
  }

  /** Borra el canal; sus apps vuelven a "Sin asignar" (y al predeterminado). */
  deleteChannel(id: string): void {
    if (!this.data) return;
    this.data.channels = this.data.channels.filter((c) => c.id !== id);
    this.data.apps = this.data.apps.filter(
      (a) => a.channelId !== id || a.running,
    );
    for (const app of this.data.apps) {
      if (app.channelId === id) app.channelId = null;
    }
    // Rust también lo desmarca; si no, un canal nuevo con el mismo id
    // aparecería con la perilla activa.
    if (this.data.dialChannelId === id) this.data.dialChannelId = null;
    this.#serial(() => api.deleteChannel(id)).catch((e) => this.#fail(e));
  }

  /** Cambia el orden solo en pantalla (mientras se arrastra una columna). */
  previewOrder(ids: string[]): void {
    if (!this.data) return;
    const byId = new Map(this.data.channels.map((c) => [c.id, c]));
    const ordered = ids
      .map((id) => byId.get(id))
      .filter((c) => c !== undefined);
    if (ordered.length === this.data.channels.length)
      this.data.channels = ordered;
  }

  /** Guarda el orden actual de la pantalla. */
  commitOrder(): void {
    // El orden se lee al ejecutarse, tras las creaciones/borrados pendientes.
    this.#serial(() =>
      api.reorderChannels(this.data?.channels.map((c) => c.id) ?? []),
    ).catch((e) => this.#fail(e));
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

  /** Muestra un error de una acción hecha fuera del almacén (p. ej. el
   * panel de "Mejorar voz"). */
  showError(e: unknown): void {
    this.#fail(e);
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

  /** Llama solo si el canal sigue existiendo (pudo borrarse con la llamada en cola). */
  #ifChannel(id: string, call: (channel: Channel) => Promise<unknown>): Promise<unknown> {
    const channel = this.#channel(id);
    return channel ? call(channel) : Promise.resolve();
  }

  /** Crear, borrar y reordenar canales van en fila, uno tras otro: así Rust
   * siempre recibe un orden que coincide con sus canales. */
  #serial<T>(call: () => Promise<T>): Promise<T> {
    this.#busy++;
    const run = this.#chain.then(call);
    this.#chain = run
      .then(
        () => {},
        () => {},
      )
      .finally(() => {
        this.#busy--;
        this.#maybeResync();
      });
    return run;
  }

  #maybeResync(): void {
    if (this.#resyncWanted && this.#slots.size === 0 && this.#busy === 0) {
      this.#resyncWanted = false;
      this.#loadState().catch(() => {});
    }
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
      let eventsBeforeLast = 0;
      while (current) {
        mine.next = null;
        eventsBeforeLast = this.#masterEvents;
        try {
          await current();
        } catch (e) {
          this.#fail(e);
        }
        current = mine.next;
      }
      this.#slots.delete(key);
      // Solo un aviso posterior al último envío: uno anterior traería un
      // valor ya superado (el aviso y la respuesta no llegan en orden fijo).
      if (
        key.startsWith("master:") &&
        this.#masterEvents > eventsBeforeLast &&
        this.#lastMaster &&
        this.data
      )
        this.data.master = this.#withPendingMaster(this.#lastMaster);
      if (key.startsWith("assign:"))
        this.#pendingAssign.delete(key.slice("assign:".length));
      this.#maybeResync();
    })();
  }

  /** Pide el estado completo; una respuesta más vieja que otra ya pedida se descarta. */
  async #loadState(): Promise<void> {
    const seq = ++this.#stateSeq;
    const data = await api.getState();
    if (seq !== this.#stateSeq) return;
    data.warnings = data.warnings.filter((w) => !this.#dismissed.has(w));
    data.apps = this.#withPendingAssigns(data.apps);
    this.#noteHeard(data.apps);
    setLanguage(data.language);
    this.data = data;
  }

  #noteHeard(apps: AppInfo[]): void {
    for (const app of apps) {
      if (app.active) this.heard.add(app.exe);
    }
  }

  /** Del aviso del Maestro, todo menos el campo que se está cambiando aquí. */
  #withPendingMaster(master: Master): Master {
    const current = this.data?.master;
    return {
      volume: current && this.#slots.has("master:volume") ? current.volume : master.volume,
      muted: current && this.#slots.has("master:mute") ? current.muted : master.muted,
    };
  }

  /** Un aviso de Rust no pisa lo que el usuario está cambiando ahora mismo. */
  #withPendingMic(mic: MicState): MicState {
    const current = this.data?.mic;
    if (!current) return mic;
    if (this.#slots.has("mic:volume")) mic.volume = current.volume;
    if (this.#slots.has("mic:mute")) mic.muted = current.muted;
    if (this.#slots.has("mic:listen")) mic.listen = current.listen;
    if (this.#slots.has("mic:device")) {
      mic.defaultDeviceId = current.defaultDeviceId;
      mic.deviceOrder = current.deviceOrder;
    }
    if (this.#slots.has("mic:voz") && mic.voz && current.voz) mic.voz.state = current.voz.state;
    return mic;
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
    // Si ya no queda nada en curso (p. ej. falló una creación), ahora mismo.
    queueMicrotask(() => this.#maybeResync());
  }
}

export const mixer = new Mixer();
