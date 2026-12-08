<script lang="ts">
  // Una app que está usando un micrófono. Se ilumina mientras le llega voz.
  import { tr } from "./i18n.svelte";
  import type { MicApp } from "./api";
  import Icon from "./Icon.svelte";
  import { mixer } from "./mixer.svelte";

  /** Nivel a partir del cual se considera que la app está recibiendo voz. */
  const HEARING = 0.01;

  let { app, color }: { app: MicApp; color: string } = $props();

  const icon = $derived(mixer.icons[app.exe] ?? null);
  const hearing = $derived((mixer.levels.micApps[app.exe] ?? 0) > HEARING);

  $effect(() => {
    mixer.loadIcon(app.exe, true);
  });
</script>

<div
  class="chip"
  class:hearing
  style:--color={color}
  role="listitem"
  aria-label="{app.name}{hearing ? tr(', recibiendo voz', ', receiving voice') : ''}"
  title="{app.name} ({app.exe}){hearing ? tr(' · recibiendo voz', ' · receiving voice') : ''}"
>
  {#if icon}
    <img src={icon} alt="" width="18" height="18" draggable="false" />
  {:else}
    <span class="generic" aria-hidden="true"><Icon name="app" size={16} /></span>
  {/if}
  <span class="name">{app.name}</span>
</div>

<style>
  .chip {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    max-width: 100%;
    height: 30px;
    padding: 0 var(--space-3) 0 var(--space-2);
    border: 1px solid color-mix(in srgb, var(--color) 45%, transparent);
    border-radius: var(--radius-pill);
    background: color-mix(in srgb, var(--color) 10%, transparent);
    color: var(--text);
    font-size: 12.5px;
    transition:
      background 150ms,
      border-color 150ms,
      box-shadow 150ms;
  }

  /* Sin voz: atenuados el ícono y el borde, no el texto (contraste). */
  img,
  .generic {
    opacity: 0.6;
    transition: opacity 150ms;
  }

  .hearing img,
  .hearing .generic {
    opacity: 1;
  }

  /* Le está llegando voz. */
  .hearing {
    border-color: var(--color);
    background: color-mix(in srgb, var(--color) 28%, transparent);
    box-shadow: 0 0 10px color-mix(in srgb, var(--color) 55%, transparent);
  }

  img {
    flex: none;
    width: 18px;
    height: 18px;
  }

  .generic {
    flex: none;
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
    color: color-mix(in srgb, var(--color) var(--accent-text-mix), #000);
  }

  .name {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  @media (prefers-reduced-motion: reduce) {
    .chip,
    img,
    .generic {
      transition: none;
    }
  }
</style>
