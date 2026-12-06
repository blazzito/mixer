<script lang="ts">
  import type { AppInfo } from "./api";
  import { drag } from "./drag.svelte";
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
  title="{app.name} ({app.exe}){app.running ? '' : ' · cerrada'}"
  onpointerdown={(e) => drag.press(e, app, color, zone)}
  in:drag.land={app.exe}
>
  {#if icon}
    <img src={icon} alt="" width="16" height="16" draggable="false" />
  {:else}
    <span class="letter" aria-hidden="true">{app.name.charAt(0).toUpperCase()}</span>
  {/if}
  <span class="name">{app.name}</span>
</div>

<style>
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
    height: 28px;
    padding: 0 10px 0 6px;
    border: 1px solid var(--color);
    border-radius: var(--radius-pill);
    background: color-mix(in srgb, var(--color) 16%, transparent);
    color: var(--text);
    font-size: 12.5px;
    cursor: grab;
    touch-action: none;
    transition: opacity 150ms;
  }

  .idle {
    opacity: 0.55;
  }

  .closed {
    opacity: 0.35;
    border-style: dashed;
  }

  .lifted {
    opacity: 0.2;
  }

  img {
    flex: none;
    width: 16px;
    height: 16px;
  }

  .letter {
    flex: none;
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--color);
    color: #111;
    font-size: 10px;
    font-weight: 700;
  }

  .name {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
</style>
