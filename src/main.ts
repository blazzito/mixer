import { mount } from "svelte";
import { getCurrentWindow } from "@tauri-apps/api/window";
import App from "./App.svelte";
import MiniApp from "./MiniApp.svelte";
import OsdApp from "./OsdApp.svelte";
import "./styles/theme.css";

// Mixer es una app, no una página: sin el menú contextual del navegador
// (Actualizar, Imprimir, Guardar como, Inspeccionar…) en ninguna parte.
window.addEventListener("contextmenu", (e) => e.preventDefault());

// Ni los atajos del navegador: recargar, imprimir, buscar, ver código,
// guardar, zoom. En desarrollo se deja recargar para trabajar.
const BLOCKED_KEYS = new Set(["f3", "f5", "f7", "f12", "p", "f", "g", "u", "s", "r", "j", "+", "-", "=", "0"]);

window.addEventListener(
  "keydown",
  (e) => {
    const key = e.key.toLowerCase();
    const reload = key === "f5" || ((e.ctrlKey || e.metaKey) && key === "r");
    if (import.meta.env.DEV && reload) return;
    const isFunctionKey = key === "f3" || key === "f5" || key === "f7" || key === "f12";
    if ((isFunctionKey || e.ctrlKey || e.metaKey) && BLOCKED_KEYS.has(key)) {
      e.preventDefault();
    }
  },
  { capture: true },
);

const target = document.getElementById("app");
if (!target) {
  throw new Error("No se encontró el contenedor #app");
}

// La misma página sirve a las tres ventanas: la grande, el mezclador pequeño
// y el aviso del micrófono.
const VIEWS = { mini: MiniApp, osd: OsdApp } as const;
const label = getCurrentWindow().label;
const view = label === "mini" || label === "osd" ? VIEWS[label] : App;
export default mount(view, { target });
