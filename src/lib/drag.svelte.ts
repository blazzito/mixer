// Arrastrar apps entre zonas con eventos de puntero (sin HTML5 drag & drop,
// que en WebView2 no deja dibujar la píldora flotante ni las zonas a gusto).

import { cubicOut } from "svelte/easing";
import type { TransitionConfig } from "svelte/transition";
import type { AppInfo } from "./api";
import { mixer, UNASSIGNED } from "./mixer.svelte";
import { motionMs } from "./motion";

/** Movimiento mínimo (px) para que un clic se convierta en arrastre. */
const DRAG_THRESHOLD = 4;
export const DROP_MS = 150;

class Drag {
  app = $state<AppInfo | null>(null);
  color = $state("");
  /** Esquina superior izquierda de la píldora flotante. */
  x = $state(0);
  y = $state(0);
  /** Zona bajo el puntero (id de canal o UNASSIGNED), o null. */
  over = $state<string | null>(null);

  #from: string | null = null;
  #grab = { x: 0, y: 0 };
  #landing: { exe: string; x: number; y: number } | null = null;

  /** Llamar en `pointerdown` sobre una píldora. Los demás eventos se
   * escuchan en `window`: si la píldora desaparece a mitad del arrastre (la app
   * se cerró), el arrastre igual termina al soltar. */
  press(event: PointerEvent, app: AppInfo, color: string, zone: string): void {
    if (event.button !== 0 || this.app) return;
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    const start = { x: event.clientX, y: event.clientY };
    const pointer = event.pointerId;
    let started = false;

    const move = (e: PointerEvent) => {
      if (e.pointerId !== pointer) return;
      if (!started) {
        if (Math.hypot(e.clientX - start.x, e.clientY - start.y) < DRAG_THRESHOLD) return;
        started = true;
        this.app = app;
        this.color = color;
        this.#from = zone;
        this.#grab = { x: start.x - rect.left, y: start.y - rect.top };
      }
      this.x = e.clientX - this.#grab.x;
      this.y = e.clientY - this.#grab.y;
      const target = document.elementFromPoint(e.clientX, e.clientY)?.closest("[data-zone]");
      this.over = target?.getAttribute("data-zone") ?? null;
    };
    const finish = (drop: boolean) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", cancel);
      window.removeEventListener("keydown", escape);
      window.removeEventListener("blur", cancel);
      if (started) this.#end(drop);
    };
    const up = (e: PointerEvent) => {
      if (e.pointerId === pointer) finish(true);
    };
    const cancel = () => finish(false);
    const escape = (e: KeyboardEvent) => {
      if (e.key === "Escape") finish(false);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", cancel);
    window.addEventListener("keydown", escape);
    window.addEventListener("blur", cancel);
  }

  #end(drop: boolean): void {
    const app = this.app;
    const target = this.over;
    if (drop && app && target !== null && target !== this.#from) {
      const landing = { exe: app.exe, x: this.x, y: this.y };
      // Solo hay animación si la app sigue ahí y de verdad cambió de zona.
      if (mixer.assignApp(app.exe, target === UNASSIGNED ? null : target)) {
        this.#landing = landing;
        // Una app apagada cae en "Apagadas": se despliega para que se vea.
        if (!app.running && target !== UNASSIGNED) mixer.showOff.add(target);
      }
    }
    this.app = null;
    this.over = null;
    this.#from = null;
  }

  /** Transición de entrada de una píldora: si acaba de soltarse, vuela desde
   * donde se soltó hasta su sitio en la zona nueva. */
  land = (node: HTMLElement, exe: string): TransitionConfig => {
    const landing = this.#landing;
    if (!landing || landing.exe !== exe) return { duration: 0 };
    this.#landing = null;
    const rect = node.getBoundingClientRect();
    const dx = landing.x - rect.left;
    const dy = landing.y - rect.top;
    return {
      duration: motionMs(DROP_MS),
      easing: cubicOut,
      css: (_t, u) => `transform: translate(${dx * u}px, ${dy * u}px)`,
    };
  };
}

export const drag = new Drag();
