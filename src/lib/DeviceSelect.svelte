<script lang="ts">
  // Selector de salida de un canal con menú propio: ícono según el tipo de
  // dispositivo, nombre corto (completo en el tooltip) y check en el actual.
  // El menú usa la API "popover" (capa superior: no lo recorta la columna).
  // Sin `channel` es el selector del micrófono: lista las entradas y elegir
  // una la hace la predeterminada de Windows (no hay opción "Predeterminado").
  //
  // La lista es una prioridad: se usa el primero conectado y, si se va, el
  // siguiente. Se ordena arrastrando las barritas (o con las flechas sobre
  // ellas); elegir uno lo pone el primero.
  //
  // Cada dispositivo tiene una X que lo deshabilita en Windows (como el panel
  // de Sonido); los deshabilitados van en un grupo plegado al final, con un
  // check para habilitarlos de nuevo. Los que Mixer recuerda y están
  // desconectados siguen en su lugar, en amarillo y con advertencia; su X
  // los olvida.
  import { tr } from "./i18n.svelte";
  import { tick } from "svelte";
  import { flip } from "svelte/animate";
  import type { Channel, Device } from "./api";
  import { deviceIcon, shortDeviceName } from "./devices";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";
  import { mixer } from "./mixer.svelte";
  import { motionMs } from "./motion";

  let { channel = null }: { channel?: Channel | null } = $props();

  const GAP = 4;
  const MAX_WIDTH = 320;

  let trigger: HTMLButtonElement | undefined = $state();
  let menu: HTMLDivElement | undefined = $state();
  let open = $state(false);
  let showDisabled = $state(false);
  // Al presionar el botón con el menú abierto, el navegador ya lo cierra
  // (clic fuera del popover) antes del clic: sin esto se volvería a abrir.
  let openAtPointerDown: boolean | null = null;

  const mic = $derived(channel === null ? (mixer.data?.mic ?? null) : null);
  const devices = $derived(mic ? mic.devices : (mixer.data?.devices ?? []));
  const disabledDevices = $derived(
    mic ? mic.disabledDevices : (mixer.data?.disabledDevices ?? []),
  );
  const ranked = $derived(mixer.rankedDevices(channel));
  /** Orden mientras se arrastra (ids); se guarda al soltar. */
  let dragOrder = $state<string[] | null>(null);
  let dragging = $state<string | null>(null);
  const rows = $derived(
    dragOrder
      ? dragOrder.map((id) => ranked.find((d) => d.id === id)).filter((d): d is Device => !!d)
      : ranked,
  );
  // Habilitar y deshabilitar usan la misma interfaz de Windows que el micrófono.
  const canToggle = $derived(mixer.data?.mic.policyAvailable ?? false);
  const current = $derived(
    channel
      ? mixer.deviceOf(channel)
      : devices.find((d) => d.id.toLowerCase() === mic?.defaultDeviceId?.toLowerCase()),
  );
  const disconnected = $derived(channel !== null && mixer.isDisconnected(channel));
  const deviceOff = $derived(channel !== null && mixer.isDeviceDisabled(channel));
  const missingCurrent = $derived(channel ? mixer.missingDeviceOf(channel) : undefined);
  /** No se oye por el preferido, sino por otro de la lista. */
  const fallback = $derived((disconnected || deviceOff) && current !== undefined);
  const disabled = $derived(
    channel ? !mixer.data?.policyAvailable : !mic?.policyAvailable || devices.length === 0,
  );
  const defaultDevice = $derived(
    devices.find((d) => d.id.toLowerCase() === mixer.data?.defaultDeviceId?.toLowerCase()),
  );

  const label = $derived(
    current
      ? shortDeviceName(current.name)
      : disconnected
        ? tr("Desconectado", "Disconnected")
        : channel
          ? tr("Predeterminado de Windows", "Windows default")
          : tr("Sin micrófono", "No microphone"),
  );
  const icon = $derived<IconName>(
    current ? deviceIcon(current) : disconnected ? "warning" : channel ? "windows" : "mic",
  );
  const title = $derived(
    channel
      ? disabled
        ? tr(
            "Windows no permite cambiar la salida por aplicación en este equipo",
            "Windows doesn't allow changing the output per app on this PC",
          )
        : fallback
          ? deviceOff
            ? tr(
                `Suena por ${current?.name}: el preferido está deshabilitado en Windows. Puedes habilitarlo desde esta lista`,
                `Playing through ${current?.name}: the preferred one is disabled in Windows. You can enable it from this list`,
              )
            : tr(
                `Suena por ${current?.name} hasta que vuelva ${missingCurrent?.name ?? "el preferido"}`,
                `Playing through ${current?.name} until ${missingCurrent?.name ?? "the preferred one"} is back`,
              )
          : disconnected
          ? tr("No hay salidas conectadas", "No outputs connected")
          : current
            ? current.name
            : tr(
                `Predeterminado de Windows: ${defaultDevice?.name ?? "ninguno"}`,
                `Windows default: ${defaultDevice?.name ?? "none"}`,
              )
      : devices.length === 0
        ? tr("No hay micrófonos conectados", "No microphones connected")
        : disabled
          ? tr(
              "Windows no permite cambiar el micrófono en este equipo",
              "Windows doesn't allow changing the microphone on this PC",
            )
          : tr(
              `${current?.name ?? "Ninguno"} (micrófono predeterminado de Windows)`,
              `${current?.name ?? "None"} (Windows default microphone)`,
            ),
  );

  function place(): void {
    if (!trigger || !menu) return;
    const rect = trigger.getBoundingClientRect();
    menu.style.minWidth = `${rect.width}px`;
    menu.style.maxWidth = `${Math.max(rect.width, MAX_WIDTH)}px`;
    const height = menu.offsetHeight;
    const below = rect.bottom + GAP + height <= window.innerHeight;
    menu.style.top = `${below ? rect.bottom + GAP : Math.max(GAP, rect.top - GAP - height)}px`;
    menu.style.left = `${Math.min(rect.left, window.innerWidth - menu.offsetWidth - GAP)}px`;
  }

  function toggle(): void {
    if (!menu) return;
    const wasOpen = openAtPointerDown ?? open;
    openAtPointerDown = null;
    if (wasOpen) {
      if (menu.matches(":popover-open")) menu.hidePopover();
      return;
    }
    menu.showPopover();
    place();
    // Foco en la opción actual para moverse con las flechas.
    menu.querySelector<HTMLElement>('[aria-checked="true"]')?.focus();
  }

  function choose(deviceId: string | null): void {
    menu?.hidePopover();
    trigger?.focus();
    if (deviceId !== null) mixer.preferDevice(channel, deviceId);
    else if (channel) mixer.setChannelDevice(channel.id, null);
  }

  // --- Prioridad ---------------------------------------------------------------

  function isMissing(device: Device): boolean {
    return !devices.some((d) => d.id === device.id);
  }

  function startDrag(e: PointerEvent, device: Device): void {
    if (e.button !== 0) return;
    e.preventDefault();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    dragging = device.id;
    dragOrder = ranked.map((d) => d.id);
  }

  function dragMove(e: PointerEvent): void {
    if (!dragging || !dragOrder || !menu) return;
    const others = [...menu.querySelectorAll<HTMLElement>("[data-device]")].filter(
      (row) => row.dataset.device !== dragging,
    );
    // La lista no cambia de alto al reordenar: se cuenta por filas fijas.
    const index = others.filter((row) => {
      const top = row.offsetTop;
      const y = e.clientY - menu!.getBoundingClientRect().top + menu!.scrollTop;
      return y > top + row.offsetHeight / 2;
    }).length;
    const next = dragOrder.filter((id) => id !== dragging);
    next.splice(index, 0, dragging);
    if (next.join() !== dragOrder.join()) dragOrder = next;
  }

  function endDrag(save: boolean): void {
    const order = dragOrder;
    const changed = order !== null && order.join() !== ranked.map((d) => d.id).join();
    if (save && order && changed) mixer.setDeviceOrder(channel, order);
    dragging = null;
    dragOrder = null;
  }

  /** Con el foco en las barritas, las flechas mueven el dispositivo. */
  function keyMove(e: KeyboardEvent, device: Device): void {
    if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
    e.preventDefault();
    e.stopPropagation();
    const order = ranked.map((d) => d.id);
    const at = order.indexOf(device.id);
    const to = at + (e.key === "ArrowUp" ? -1 : 1);
    if (at < 0 || to < 0 || to >= order.length) return;
    order.splice(at, 1);
    order.splice(to, 0, device.id);
    const handle = e.currentTarget as HTMLElement;
    mixer.setDeviceOrder(channel, order);
    void tick().then(() => handle.focus());
  }

  function onmenukeydown(e: KeyboardEvent): void {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp" && e.key !== "Home" && e.key !== "End") return;
    e.preventDefault();
    const items = [...(menu?.querySelectorAll<HTMLElement>('[role="menuitemradio"]') ?? [])];
    const index = items.indexOf(document.activeElement as HTMLElement);
    const next =
      e.key === "Home"
        ? 0
        : e.key === "End"
          ? items.length - 1
          : (index + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length;
    items[next]?.focus();
  }

  // Si el tablero se desplaza o la ventana cambia de tamaño, el menú se cierra.
  $effect(() => {
    if (!open) return;
    const close = () => menu?.hidePopover();
    window.addEventListener("resize", close);
    window.addEventListener("scroll", close, true);
    return () => {
      window.removeEventListener("resize", close);
      window.removeEventListener("scroll", close, true);
    };
  });

  function isCurrent(device: Device): boolean {
    return current?.id === device.id;
  }

  /** Lo deshabilita o habilita en Windows; el menú sigue abierto. */
  function setEnabled(device: Device, enabled: boolean): void {
    mixer.setDeviceEnabled(device.id, enabled, channel === null);
    void tick().then(place);
  }

  function toggleDisabledGroup(): void {
    showDisabled = !showDisabled;
    void tick().then(place);
  }
</script>

<button
  bind:this={trigger}
  type="button"
  class="trigger"
  class:open
  class:disconnected={disconnected || deviceOff}
  {disabled}
  {title}
  aria-haspopup="menu"
  aria-expanded={open}
  aria-label={channel
    ? tr(`Salida de ${channel.name}: ${label}`, `${channel.name} output: ${label}`)
    : tr(`Micrófono: ${label}`, `Microphone: ${label}`)}
  onpointerdown={() => (openAtPointerDown = open)}
  onclick={toggle}
>
  <Icon name={icon} size={15} />
  <span class="name">{label}</span>
  <span class="chevron"><Icon name="chevron" size={14} /></span>
</button>

<!-- En la ventana y no en las barritas: al reordenar, la fila se mueve en el
     documento y el navegador puede soltar la captura del puntero. -->
<svelte:window
  onpointermove={dragging ? dragMove : undefined}
  onpointerup={dragging ? () => endDrag(true) : undefined}
  onpointercancel={dragging ? () => endDrag(false) : undefined}
/>

<div
  bind:this={menu}
  class="menu"
  popover="auto"
  role="menu"
  tabindex="-1"
  aria-label={channel ? tr("Salidas", "Outputs") : tr("Micrófonos", "Microphones")}
  ontoggle={(e) => {
    open = (e as ToggleEvent).newState === "open";
    // Cerrado con Esc a medio arrastrar: no se guarda.
    if (!open) endDrag(false);
    // Cerrado con Esc (el foco estaba en el menú): vuelve al botón.
    const active = document.activeElement;
    if (!open && (active === document.body || menu?.contains(active))) trigger?.focus();
  }}
  onkeydown={onmenukeydown}
>
  {#if channel}
    <button
      type="button"
      class="item windows"
      role="menuitemradio"
      aria-checked={channel.deviceId === null}
      title={tr(
        `Predeterminado de Windows: ${defaultDevice?.name ?? "ninguno"}`,
        `Windows default: ${defaultDevice?.name ?? "none"}`,
      )}
      onclick={() => choose(null)}
    >
      <Icon name="windows" size={15} />
      <span class="name">{tr("Predeterminado de Windows", "Windows default")}</span>
      {#if channel.deviceId === null}<span class="check"><Icon name="check" size={14} /></span>{/if}
    </button>
    <div class="separator"></div>
  {/if}
  {#each rows as device, i (device.id)}
    {@const missing = isMissing(device)}
    <div
      class="row"
      class:missing
      class:dragging={dragging === device.id}
      data-device={device.id}
      animate:flip={{ duration: motionMs(120) }}
    >
      <button
        type="button"
        class="grip"
        title={tr("Arrastra para cambiar la prioridad", "Drag to change the priority")}
        aria-label={tr(
          `Prioridad ${i + 1}: ${device.name} (flechas arriba y abajo para moverlo)`,
          `Priority ${i + 1}: ${device.name} (up and down arrows to move it)`,
        )}
        onpointerdown={(e) => startDrag(e, device)}
        onkeydown={(e) => keyMove(e, device)}
      >
        <Icon name="grip" size={16} />
      </button>
      <button
        type="button"
        class="item"
        role="menuitemradio"
        aria-checked={isCurrent(device)}
        title={missing
          ? tr(
              `${device.name} (desconectado: se usará cuando vuelva, según su lugar en la lista)`,
              `${device.name} (disconnected: it will be used when it's back, by its place in the list)`,
            )
          : device.name}
        onclick={() => choose(device.id)}
      >
        <Icon name={missing ? "warning" : deviceIcon(device)} size={15} />
        <span class="name">{shortDeviceName(device.name)}</span>
        {#if isCurrent(device)}<span class="check"><Icon name="check" size={14} /></span>{/if}
      </button>
      {#if missing}
        <button
          type="button"
          class="row-action"
          title={tr("Olvidar este dispositivo", "Forget this device")}
          aria-label={tr(`Olvidar ${device.name}`, `Forget ${device.name}`)}
          onclick={() => {
            mixer.forgetDevice(device.id, channel === null);
            void tick().then(place);
          }}
        >
          <Icon name="close" size={13} />
        </button>
      {:else if canToggle}
        <button
          type="button"
          class="row-action"
          title={tr("Deshabilitar en Windows", "Disable in Windows")}
          aria-label={tr(`Deshabilitar ${device.name} en Windows`, `Disable ${device.name} in Windows`)}
          onclick={() => setEnabled(device, false)}
        >
          <Icon name="close" size={13} />
        </button>
      {/if}
    </div>
  {/each}
  {#if disabledDevices.length > 0}
    <div class="separator"></div>
    <button
      type="button"
      class="group"
      aria-expanded={showDisabled}
      onclick={toggleDisabledGroup}
    >
      <span class="name">{tr("Deshabilitados", "Disabled")} ({disabledDevices.length})</span>
      <span class="chevron" class:up={showDisabled}><Icon name="chevron" size={14} /></span>
    </button>
    {#if showDisabled}
      {#each disabledDevices as device (device.id)}
        <div class="row off" title={tr(`${device.name} (deshabilitado en Windows)`, `${device.name} (disabled in Windows)`)}>
          <Icon name={deviceIcon(device)} size={15} />
          <span class="name">{shortDeviceName(device.name)}</span>
          {#if canToggle}
            <button
              type="button"
              class="row-action enable"
              title={tr("Habilitar en Windows", "Enable in Windows")}
              aria-label={tr(`Habilitar ${device.name} en Windows`, `Enable ${device.name} in Windows`)}
              onclick={() => setEnabled(device, true)}
            >
              <Icon name="check" size={14} />
            </button>
          {/if}
        </div>
      {/each}
    {/if}
  {/if}
</div>

<style>
  .trigger {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    height: 32px;
    padding: 0 var(--space-2) 0 var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--bg-header);
    color: var(--text);
    font: inherit;
    font-size: 12.5px;
    text-align: left;
    cursor: pointer;
  }

  .trigger > :global(svg:first-child) {
    color: var(--text-secondary);
  }

  .trigger:hover:not(:disabled),
  .trigger.open {
    border-color: var(--border-hover);
  }

  .trigger:focus-visible {
    outline: 2px solid var(--color, var(--master));
    outline-offset: 1px;
  }

  .trigger:disabled {
    color: var(--text-secondary);
    cursor: default;
  }

  .trigger.disconnected {
    border-color: color-mix(in srgb, var(--warning) 55%, transparent);
    color: var(--warning-text);
  }

  .trigger.disconnected > :global(svg:first-child) {
    color: var(--warning);
  }

  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .chevron {
    display: flex;
    color: var(--text-secondary);
    transition: transform 120ms;
  }

  .open .chevron,
  .chevron.up {
    transform: rotate(180deg);
  }

  .row {
    position: relative;
    display: flex;
    align-items: center;
  }

  /* La X sale al pasar por la fila (o con el foco), encima del final de la
   * opción, sin mover el texto. */
  .row-action {
    position: absolute;
    right: var(--space-1);
    display: flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    padding: 0;
    border: none;
    border-radius: 5px;
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
    opacity: 0;
  }

  .row:hover .row-action,
  .row-action:focus-visible {
    opacity: 1;
  }

  .row-action:hover,
  .row-action:focus-visible {
    background: var(--overlay-1);
    color: var(--text-strong);
    outline: none;
  }

  .row:has(.row-action) .item {
    padding-right: 32px;
  }

  .row.missing .item {
    color: var(--warning-text);
  }

  .row.missing .item > :global(svg:first-child) {
    color: var(--warning);
  }

  .grip {
    display: grid;
    flex-shrink: 0;
    place-items: center;
    width: 26px;
    height: 32px;
    padding: 0;
    border: none;
    border-radius: 5px;
    background: transparent;
    color: var(--text-secondary);
    cursor: grab;
    touch-action: none;
  }

  .grip:hover,
  .grip:focus-visible {
    color: var(--text);
    outline: none;
  }

  .grip:focus-visible {
    background: var(--overlay-1);
  }

  .row.dragging {
    z-index: 1;
    border-radius: 5px;
    background: var(--overlay-2);
  }

  .row.dragging .grip {
    cursor: grabbing;
  }

  /* Alineado con los nombres de la lista, que llevan las barritas. */
  .item.windows {
    padding-left: calc(26px + var(--space-2));
  }

  .row.off {
    gap: var(--space-2);
    height: 32px;
    padding: 0 32px 0 var(--space-2);
    color: var(--text-secondary);
    font-size: 12.5px;
  }

  .row.off .row-action {
    opacity: 1;
  }

  .row-action.enable:hover,
  .row-action.enable:focus-visible {
    color: color-mix(in srgb, var(--color, var(--master)) var(--accent-text-mix), #000);
  }

  .group {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    height: 28px;
    padding: 0 var(--space-2);
    border: none;
    border-radius: 5px;
    background: transparent;
    color: var(--text-secondary);
    font: inherit;
    font-size: 11.5px;
    text-align: left;
    cursor: pointer;
  }

  .group:hover,
  .group:focus-visible {
    background: var(--overlay-1);
    color: var(--text);
    outline: none;
  }

  /* El popover del navegador viene centrado: se coloca a mano bajo el botón. */
  .menu {
    position: fixed;
    inset: auto;
    margin: 0;
    padding: var(--space-1);
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg-column);
    color: var(--text);
    box-shadow: 0 10px 28px var(--shadow-strong);
    outline: none;
  }

  .item {
    display: flex;
    flex: 1;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    min-width: 0;
    height: 32px;
    padding: 0 var(--space-2);
    border: none;
    border-radius: 5px;
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: 12.5px;
    text-align: left;
    cursor: pointer;
  }

  .item > :global(svg:first-child) {
    color: var(--text-secondary);
  }

  .item:hover,
  .item:focus-visible {
    background: var(--overlay-1);
    outline: none;
  }

  .item[aria-checked="true"] {
    color: var(--text-strong);
  }

  .check {
    display: flex;
    color: color-mix(in srgb, var(--color, var(--master)) var(--accent-text-mix), #000);
  }

  .separator {
    height: 1px;
    margin: var(--space-1) var(--space-2);
    background: var(--border);
  }
</style>
