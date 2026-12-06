<script lang="ts">
  // Fase 2: vista provisional de diagnóstico del motor (la reemplaza el
  // mezclador de la fase 3). Muestra el estado y los eventos en vivo.
  import { onMount } from "svelte";
  import { api, events, type MixerState, type LevelsPayload } from "./lib/api";

  let mixer = $state<MixerState | null>(null);
  let error = $state("");
  let levels = $state<LevelsPayload | null>(null);
  let log = $state<string[]>([]);

  function note(line: string) {
    log = [`${new Date().toLocaleTimeString()}  ${line}`, ...log].slice(0, 30);
  }

  async function refresh() {
    try {
      mixer = await api.getState();
      error = "";
    } catch (e) {
      error = String(e);
    }
  }

  onMount(() => {
    refresh();
    const unlisten = [
      events.onSessions((apps) => {
        note(`sessions-changed (${apps.length} apps)`);
        refresh();
      }),
      events.onDevices((d) => {
        note(`devices-changed (${d.devices.length} salidas)`);
        refresh();
      }),
      events.onLevels((l) => (levels = l)),
    ];
    return () => {
      unlisten.forEach((p) => p.then((f) => f()));
    };
  });

  const deviceName = (id: string | null) =>
    id === null
      ? "Predeterminado de Windows"
      : (mixer?.devices.find((d) => d.id === id)?.name ?? "Desconectado");
</script>

<main class="debug">
  <header>
    <h1>Mixer · diagnóstico del motor (fase 2)</h1>
    <button onclick={refresh}>Actualizar</button>
  </header>

  {#if error}<p class="error">{error}</p>{/if}

  {#if mixer}
    {#each mixer.warnings as w}<p class="warn">{w}</p>{/each}
    <p class="muted">
      Maestro {Math.round(mixer.master.volume * 100)} %{mixer.master.muted ? " (silencio)" : ""} ·
      salida por app: {mixer.policyAvailable ? "disponible" : "NO disponible"}
    </p>

    <section>
      <h2>Canales</h2>
      <table>
        <tbody>
          {#each mixer.channels as ch}
            <tr>
              <td style:color={ch.color}>{ch.name}</td>
              <td class="muted">{ch.id}</td>
              <td>{Math.round(ch.volume * 100)} %{ch.muted ? " 🔇" : ""}</td>
              <td>{ch.connected ? deviceName(ch.deviceId) : "Desconectado"}</td>
              <td class="meter"><span style:width="{(levels?.channels[ch.id] ?? 0) * 100}%"></span></td>
            </tr>
          {/each}
        </tbody>
      </table>
    </section>

    <section>
      <h2>Apps</h2>
      <table>
        <tbody>
          {#each mixer.apps as app}
            <tr class:off={!app.active}>
              <td>{app.exe}</td>
              <td>{app.channelId ?? "Sin asignar"}</td>
              <td class="muted">{app.running ? (app.active ? "suena" : "abierta") : "cerrada"}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </section>

    <section>
      <h2>Salidas</h2>
      <ul>
        {#each mixer.devices as d}
          <li>
            {d.name}{d.id === mixer.defaultDeviceId ? " (predeterminada)" : ""}
            <code>{d.id}</code>
          </li>
        {/each}
      </ul>
    </section>
  {/if}

  <section>
    <h2>Eventos</h2>
    <pre>{log.join("\n")}</pre>
  </section>
</main>

<style>
  .debug {
    height: 100vh;
    overflow: auto;
    padding: 16px 20px;
    user-select: text;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  h1 {
    font-size: 16px;
    margin: 0;
  }
  h2 {
    font-size: 12px;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--text-secondary);
    margin: 18px 0 6px;
  }
  table {
    border-collapse: collapse;
  }
  td {
    padding: 3px 14px 3px 0;
  }
  .muted,
  .off td {
    color: var(--text-secondary);
  }
  .warn {
    color: #f5b03a;
  }
  .error {
    color: #ff6b6b;
  }
  .meter {
    width: 120px;
  }
  .meter span {
    display: block;
    height: 4px;
    border-radius: 2px;
    background: var(--meter);
  }
  code {
    color: var(--text-secondary);
    font-size: 11px;
    margin-left: 6px;
  }
  pre {
    font-size: 11px;
    color: var(--text-secondary);
  }
  button {
    background: var(--bg-column);
    color: var(--text);
    border: 1px solid #343b44;
    border-radius: 6px;
    padding: 4px 10px;
  }
</style>
