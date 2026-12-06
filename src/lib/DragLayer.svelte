<script lang="ts">
  // La píldora que sigue al puntero mientras se arrastra.
  import { drag } from "./drag.svelte";
  import Icon from "./Icon.svelte";
  import { mixer } from "./mixer.svelte";

  const icon = $derived(drag.app ? (mixer.icons[drag.app.exe] ?? null) : null);
</script>

{#if drag.app}
  <div class="ghost" style:--color={drag.color} style:left="{drag.x}px" style:top="{drag.y}px">
    {#if icon}
      <img src={icon} alt="" width="18" height="18" />
    {:else}
      <Icon name="app" size={16} />
    {/if}
    <span>{drag.app.name}</span>
  </div>
{/if}

<style>
  .ghost {
    position: fixed;
    z-index: 100;
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    height: 30px;
    padding: 0 var(--space-3) 0 var(--space-2);
    border: 1px solid var(--color);
    border-radius: var(--radius-pill);
    background: color-mix(in srgb, var(--color) 30%, var(--bg-column));
    color: var(--text);
    font-size: 12.5px;
    white-space: nowrap;
    pointer-events: none;
    box-shadow:
      0 8px 22px var(--shadow-strong),
      0 0 0 1px var(--shadow-soft);
    transform: scale(1.04);
    cursor: grabbing;
  }

  img {
    width: 18px;
    height: 18px;
  }
</style>
