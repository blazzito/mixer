<script lang="ts">
  import { tr } from "./i18n.svelte";
  import type { AppInfo } from "./api";
  import { drag } from "./drag.svelte";
  import Icon from "./Icon.svelte";
  import { mixer } from "./mixer.svelte";

  let { app, color, zone }: { app: AppInfo; color: string; zone: string } = $props();

  const icon = $derived(mixer.icons[app.exe] ?? null);
  const lifted = $derived(drag.app?.exe === app.exe);

  $effect(() => {
    mixer.loadIcon(app.exe, app.running);
  });
</script>

<div
  class="chip"
  class:idle={!app.active}
  class:closed={!app.running}
  class:lifted
  style:--color={color}
  role="listitem"
  title="{app.name} ({app.exe}){app.running ? '' : tr(' · cerrada', ' · closed')}"
  onpointerdown={(e) => drag.press(e, app, color, zone)}
  in:drag.land={app.exe}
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
    border: 1px solid color-mix(in srgb, var(--color) 80%, transparent);
    border-radius: var(--radius-pill);
    background: color-mix(in srgb, var(--color) 22%, transparent);
    color: var(--text);
    font-size: 12.5px;
    cursor: grab;
    touch-action: none;
    transition: opacity 150ms;
  }

  /* Abierta pero sin sonar. */
  .idle {
    opacity: 0.45;
  }

  /* Asignada pero cerrada. */
  .closed {
    opacity: 0.35;
    border-style: dashed;
  }

  /* La original mientras se arrastra la copia. */
  .lifted {
    opacity: 0.3;
  }

  img {
    flex: none;
    width: 18px;
    height: 18px;
  }

  /* Sin ícono propio: ícono genérico de app. */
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
    .chip {
      transition: none;
    }
  }
</style>
