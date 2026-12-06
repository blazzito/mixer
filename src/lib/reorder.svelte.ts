// Reordenar canales arrastrando su cabecera. Mientras se arrastra, las
// columnas se reacomodan en pantalla (con animación); al soltar se guarda el
// orden en Rust. Escape o perder el foco devuelven el orden original.

import { mixer } from "./mixer.svelte";

const DRAG_THRESHOLD = 4;
/** Cerca de los bordes del tablero, este se desplaza solo (px por cuadro). */
const EDGE_ZONE = 48;
const EDGE_SPEED = 12;

class Reorder {
  /** Canal que se está moviendo, o null. */
  id = $state<string | null>(null);

  press(event: PointerEvent, id: string): void {
    if (event.button !== 0 || this.id || !mixer.data) return;
    // El engranaje y otros botones de la cabecera no inician el arrastre.
    if ((event.target as Element).closest("button")) return;
    const original = mixer.data.channels.map((c) => c.id);
    const start = event.clientX;
    const pointer = event.pointerId;
    const board = (event.currentTarget as Element).closest<HTMLElement>(".board");
    let started = false;
    let lastX = start;
    let frame = 0;

    // Con muchos canales hay scroll horizontal: al acercarse al borde se
    // desplaza el tablero para poder llevar la columna hasta allí.
    const autoScroll = () => {
      frame = 0;
      if (!board || !started) return;
      const rect = board.getBoundingClientRect();
      const speed =
        lastX < rect.left + EDGE_ZONE ? -EDGE_SPEED : lastX > rect.right - EDGE_ZONE ? EDGE_SPEED : 0;
      if (speed === 0) return;
      const before = board.scrollLeft;
      board.scrollLeft += speed;
      if (board.scrollLeft !== before) this.#moveTo(id, lastX);
      frame = requestAnimationFrame(autoScroll);
    };

    const move = (e: PointerEvent) => {
      if (e.pointerId !== pointer) return;
      if (!started) {
        if (Math.abs(e.clientX - start) < DRAG_THRESHOLD) return;
        started = true;
        this.id = id;
      }
      lastX = e.clientX;
      this.#moveTo(id, e.clientX);
      if (frame === 0) frame = requestAnimationFrame(autoScroll);
    };
    const finish = (keep: boolean) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", cancel);
      window.removeEventListener("keydown", escape);
      window.removeEventListener("blur", cancel);
      cancelAnimationFrame(frame);
      frame = 0;
      if (!started) return;
      this.id = null;
      const now = mixer.data?.channels.map((c) => c.id) ?? [];
      if (!keep) {
        mixer.previewOrder(original);
      } else if (now.join() !== original.join()) {
        mixer.commitOrder();
      }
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

  /** Pone el canal en el hueco que corresponde a la x del puntero. Se usa el
   * centro de cada columna *sin* la arrastrada, así no oscila al cruzarlas. */
  #moveTo(id: string, x: number): void {
    const columns = [
      ...document.querySelectorAll<HTMLElement>("[data-channel]"),
    ];
    const others = columns.filter((el) => el.dataset.channel !== id);
    let index = others.findIndex((el) => {
      const rect = el.getBoundingClientRect();
      return x < rect.left + rect.width / 2;
    });
    if (index === -1) index = others.length;
    const ids = others.map((el) => el.dataset.channel ?? "");
    ids.splice(index, 0, id);
    const current = mixer.data?.channels.map((c) => c.id) ?? [];
    if (ids.join() !== current.join()) mixer.previewOrder(ids);
  }
}

export const reorder = new Reorder();
