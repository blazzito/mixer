<script lang="ts">
  // La píldora que sigue al puntero mientras se arrastra.
  import { drag } from "./drag.svelte";
  import { mixer } from "./mixer.svelte";

  const icon = $derived(drag.app ? (mixer.icons[drag.app.exe] ?? null) : null);
</script>

{#if drag.app}
  <div class="ghost" style:--color={drag.color} style:left="{drag.x}px" style:top="{drag.y}px">
    {#if icon}
      <img src={icon} alt="" width="16" height="16" />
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
    gap: 6px;
    height: 28px;
    padding: 0 10px 0 6px;
    border: 1px solid var(--color);
    border-radius: var(--radius-pill);
    background: color-mix(in srgb, var(--color) 30%, var(--bg-column));
    color: var(--text);
    font-size: 12.5px;
    white-space: nowrap;
    pointer-events: none;
    box-shadow: 0 6px 18px rgb(0 0 0 / 0.45);
    transform: scale(1.04);
    cursor: grabbing;
  }

  img {
    width: 16px;
    height: 16px;
  }
</style>
