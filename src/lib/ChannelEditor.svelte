<script lang="ts">
  // Editor de un canal: nombre, color, ícono y eliminar. Los cambios se
  // aplican al momento (Rust valida cada uno).
  import { tr } from "./i18n.svelte";
  import { untrack } from "svelte";
  import type { AppKind, Channel } from "./api";
  import Icon from "./Icon.svelte";
  import { CHANNEL_ICONS, iconLabel, iconOrDefault, type IconName } from "./icons";
  import { MAX_CHANNEL_NAME, mixer, PALETTE } from "./mixer.svelte";

  let { channel, onclose }: { channel: Channel; onclose: () => void } = $props();

  const CONFIRM_MS = 4000;

  let dialog: HTMLDialogElement | undefined = $state();
  let input: HTMLInputElement | undefined = $state();
  // Se edita una copia del nombre: solo se manda si es válido.
  let name = $state(untrack(() => channel.name));
  let confirmTimer: ReturnType<typeof setTimeout> | undefined;
  let confirming = $state(false);
  /** El clic empezó en el fondo. Si empezó dentro (p. ej. seleccionando el
   * nombre con el mouse) y se suelta fuera, no hay que cerrar. */
  let pressedBackdrop = false;

  const trimmed = $derived(name.trim());
  // Mismas reglas que Rust: 1..=32 caracteres, sin caracteres de control.
  const nameValid = $derived(
    trimmed.length > 0 &&
      [...trimmed].length <= MAX_CHANNEL_NAME &&
      !/\p{Cc}/u.test(trimmed),
  );
  const apps = $derived(mixer.appsIn(channel.id).length);

  /** Tipos de app que un canal puede recibir solo (en el idioma en uso). */
  function kinds(): { kind: AppKind; label: string; icon: IconName }[] {
    return [
      { kind: "game", label: tr("Juegos", "Games"), icon: "gamepad" },
      { kind: "chat", label: tr("Chat", "Chat"), icon: "chat" },
      { kind: "browser", label: tr("Navegadores", "Browsers"), icon: "globe" },
      { kind: "media", label: tr("Música y video", "Music & video"), icon: "music" },
    ];
  }

  /** Canal que recibe hoy ese tipo, si no es este. */
  function ownerOf(kind: AppKind): string | null {
    const owner = mixer.data?.channels.find((c) => c.id !== channel.id && c.autoKinds.includes(kind));
    return owner?.name ?? null;
  }

  function toggleKind(kind: AppKind): void {
    const kinds = channel.autoKinds.includes(kind)
      ? channel.autoKinds.filter((k) => k !== kind)
      : [...channel.autoKinds, kind];
    void mixer.setChannelKinds(channel.id, kinds);
  }

  // Al abrir: el foco va al nombre, ya seleccionado para reescribirlo.
  $effect(() => {
    if (!dialog || dialog.open) return;
    dialog.showModal();
    input?.focus();
    input?.select();
  });

  // Si el nombre cambia desde fuera (p. ej. Rust rechazó uno y se recargó el
  // estado), se refleja aquí mientras no se esté escribiendo.
  $effect(() => {
    const current = channel.name;
    if (untrack(() => document.activeElement !== input)) name = current;
  });

  $effect(() => () => clearTimeout(confirmTimer));

  function saveName(): void {
    if (nameValid && trimmed !== channel.name) {
      mixer.updateChannel(channel.id, { name: trimmed });
    }
  }

  function close(): void {
    saveName();
    // close() devuelve el foco a quien abrió el editor (el engranaje).
    dialog?.close();
    onclose();
  }

  function remove(): void {
    if (!confirming) {
      confirming = true;
      // Si no se confirma pronto, se desarma.
      confirmTimer = setTimeout(() => (confirming = false), CONFIRM_MS);
      return;
    }
    clearTimeout(confirmTimer);
    dialog?.close();
    mixer.deleteChannel(channel.id);
    onclose();
  }
</script>

<dialog
  bind:this={dialog}
  style:--color={channel.color}
  aria-labelledby="editor-title"
  oncancel={(e) => {
    e.preventDefault();
    close();
  }}
  onpointerdown={(e) => (pressedBackdrop = e.target === dialog)}
  onclick={(e) => {
    // Clic en el fondo (fuera de la tarjeta) = cerrar.
    if (pressedBackdrop && e.target === dialog) close();
    pressedBackdrop = false;
  }}
>
  <div class="card">
    <header>
      <span class="badge"><Icon name={iconOrDefault(channel.icon)} size={16} /></span>
      <h2 id="editor-title">{tr("Editar canal", "Edit channel")}</h2>
      <button type="button" class="ghost" aria-label={tr("Cerrar", "Close")} onclick={close}>
        <Icon name="close" size={16} />
      </button>
    </header>

    <label class="field">
      <span>{tr("Nombre", "Name")}</span>
      <input
        type="text"
        bind:this={input}
        bind:value={name}
        spellcheck="false"
        autocomplete="off"
        class:invalid={!nameValid}
        onblur={saveName}
        onkeydown={(e) => {
          if (e.key === "Enter") saveName();
        }}
      />
      {#if !nameValid}
        <small>
          {tr(
            `Escribe un nombre (máximo ${MAX_CHANNEL_NAME} caracteres).`,
            `Type a name (at most ${MAX_CHANNEL_NAME} characters).`,
          )}
        </small>
      {/if}
    </label>

    <fieldset>
      <legend>{tr("Color", "Color")}</legend>
      <div class="swatches">
        {#each PALETTE as color (color)}
          <button
            type="button"
            class="swatch"
            class:selected={channel.color === color}
            style:--swatch={color}
            aria-label="Color {color}"
            aria-pressed={channel.color === color}
            onclick={() => mixer.updateChannel(channel.id, { color })}
          ></button>
        {/each}
        <label class="swatch custom" title="Otro color" class:selected={!PALETTE.some((c) => c === channel.color)}>
          <input
            type="color"
            value={channel.color}
            aria-label={tr("Otro color", "Another color")}
            oninput={(e) => mixer.updateChannel(channel.id, { color: e.currentTarget.value })}
          />
          <Icon name="plus" size={14} />
        </label>
      </div>
    </fieldset>

    <fieldset>
      <legend>{tr("Ícono", "Icon")}</legend>
      <div class="icons">
        {#each CHANNEL_ICONS as icon (icon)}
          <button
            type="button"
            class="icon"
            class:selected={channel.icon === icon}
            aria-label={iconLabel(icon)}
            aria-pressed={channel.icon === icon}
            title={iconLabel(icon)}
            onclick={() => mixer.updateChannel(channel.id, { icon })}
          >
            <Icon name={icon} size={18} />
          </button>
        {/each}
      </div>
    </fieldset>

    <fieldset>
      <legend>{tr("Apps automáticas", "Automatic apps")}</legend>
      <div class="kinds">
        {#each kinds() as { kind, label, icon } (kind)}
          {@const owner = ownerOf(kind)}
          <button
            type="button"
            class="kind"
            class:selected={channel.autoKinds.includes(kind)}
            aria-pressed={channel.autoKinds.includes(kind)}
            title={channel.autoKinds.includes(kind)
              ? tr(`Las apps de este tipo llegan solas a ${channel.name}`, `Apps of this kind go to ${channel.name} on their own`)
              : owner
                ? tr(`Ahora van a ${owner}: elegirlo las trae aquí`, `They go to ${owner} now: choosing it brings them here`)
                : tr(`Nadie las recibe: elegirlo las trae aquí`, `No channel takes them: choosing it brings them here`)}
            onclick={() => toggleKind(kind)}
          >
            <Icon name={icon} size={15} />
            <span class="kind-name">{label}</span>
            {#if !channel.autoKinds.includes(kind) && owner}
              <span class="owner">{tr(`en ${owner}`, `in ${owner}`)}</span>
            {/if}
          </button>
        {/each}
      </div>
      <p class="note">
        {tr(
          "Las apps nuevas de estos tipos llegan solas a este canal. Si mueves una a mano, manda tu elección.",
          "New apps of these kinds go to this channel on their own. If you move one by hand, your choice wins.",
        )}
      </p>
    </fieldset>

    <footer>
      <button type="button" class="delete" class:confirming onclick={remove}>
        <Icon name="trash" size={15} />
        {#if confirming}
          {tr("¿Eliminar? Clic otra vez", "Delete? Click again")}
        {:else}
          {tr("Eliminar canal", "Delete channel")}
        {/if}
      </button>
      {#if confirming && apps > 0}
        <span class="hint">
          {apps === 1
            ? tr('Su app vuelve a "Sin asignar".', 'Its app goes back to "Unassigned".')
            : tr(`Sus ${apps} apps vuelven a "Sin asignar".`, `Its ${apps} apps go back to "Unassigned".`)}
        </span>
      {/if}
      <button type="button" class="done" onclick={close}>Listo</button>
    </footer>
  </div>
</dialog>

<style>
  dialog {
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
    width: 340px;
    padding: var(--space-4);
    border: 1px solid var(--border);
    border-top: 3px solid var(--color);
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
    background: color-mix(in srgb, var(--color) 18%, transparent);
    color: color-mix(in srgb, var(--color) var(--accent-text-mix), #000);
  }

  h2 {
    flex: 1;
    margin: 0;
    font-size: 14px;
    font-weight: 600;
  }

  .field,
  fieldset {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    border: none;
  }

  .field > span,
  legend {
    padding: 0;
    margin-bottom: var(--space-2);
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }

  input[type="text"] {
    height: 34px;
    padding: 0 var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--bg-header);
    color: var(--text);
    font: inherit;
    user-select: text;
  }

  input[type="text"]:focus {
    border-color: var(--color);
    outline: none;
  }

  input.invalid {
    border-color: var(--danger);
  }

  small {
    color: var(--danger-text);
    font-size: 11.5px;
  }

  .swatches,
  .icons {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    gap: var(--space-2);
  }

  .icons {
    grid-template-columns: repeat(6, 1fr);
  }

  .kinds {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--space-2);
  }

  .kind {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
    height: 34px;
    padding: 0 var(--space-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--bg-header);
    color: var(--text-secondary);
    font-size: 12.5px;
    text-align: left;
  }

  .kind:hover {
    border-color: var(--border-hover);
    color: var(--text);
  }

  .kind:focus-visible {
    outline: 2px solid var(--color);
    outline-offset: 1px;
  }

  .kind.selected {
    border-color: var(--color);
    background: color-mix(in srgb, var(--color) 14%, var(--bg-header));
    color: var(--text-strong);
  }

  .kind-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .owner {
    flex-shrink: 1;
    min-width: 0;
    max-width: 55%;
    overflow: hidden;
    color: var(--text-secondary);
    font-size: 10.5px;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .note {
    margin: 0;
    color: var(--text-secondary);
    font-size: 11.5px;
    line-height: 1.4;
  }

  button {
    font: inherit;
    cursor: pointer;
  }

  .swatch {
    position: relative;
    display: grid;
    place-items: center;
    aspect-ratio: 1;
    padding: 0;
    border: 2px solid transparent;
    border-radius: 50%;
    background: var(--swatch);
    background-clip: padding-box;
    color: var(--text-secondary);
    cursor: pointer;
  }

  .swatch.selected {
    box-shadow:
      0 0 0 2px var(--bg-column),
      0 0 0 4px var(--text);
  }

  .custom {
    border: 1px dashed var(--border-hover);
    background: transparent;
  }

  .custom.selected {
    border-style: solid;
    background: var(--color);
    color: var(--on-accent);
  }

  .custom input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    opacity: 0;
    cursor: pointer;
  }

  .icon {
    display: grid;
    place-items: center;
    height: 36px;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text-secondary);
  }

  .icon:hover {
    color: var(--text);
    border-color: var(--border-hover);
  }

  .icon.selected {
    border-color: var(--color);
    background: color-mix(in srgb, var(--color) 16%, transparent);
    color: color-mix(in srgb, var(--color) var(--accent-text-mix), #000);
  }

  button:focus-visible,
  .custom:focus-within {
    outline: 2px solid var(--color);
    outline-offset: 2px;
  }

  footer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    padding-top: var(--space-1);
  }

  .delete {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    height: 32px;
    padding: 0 var(--space-3);
    border: 1px solid color-mix(in srgb, var(--danger) 30%, transparent);
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--danger-text);
  }

  .delete:hover,
  .delete.confirming {
    border-color: var(--danger);
    background: color-mix(in srgb, var(--danger) 18%, transparent);
  }

  .hint {
    order: 3;
    width: 100%;
    color: var(--text-secondary);
    font-size: 11.5px;
  }

  .done {
    margin-left: auto;
    height: 32px;
    padding: 0 var(--space-4);
    border: none;
    border-radius: var(--radius-control);
    background: var(--color);
    color: var(--on-accent);
    font-weight: 600;
  }

  .ghost {
    display: grid;
    place-items: center;
    padding: var(--space-1);
    border: none;
    border-radius: 4px;
    background: transparent;
    color: var(--text-secondary);
  }

  .ghost:hover {
    background: var(--overlay-2);
    color: var(--text);
  }
</style>
