// Actualizaciones: lo que se ve en el diálogo y la versión nueva encontrada
// al abrir Mixer, que sale como aviso hasta que se acepta o se descarta.

import type { UpdateStatus } from "./api";

type Available = Extract<UpdateStatus, { state: "available" }>;

class Updates {
  /** Lo que muestra el diálogo (null: cerrado). */
  status = $state<UpdateStatus | null>(null);
  /** Versión nueva para el aviso. */
  found = $state<Available | null>(null);

  receive(next: UpdateStatus): void {
    if (next.state === "available" && next.quiet) {
      this.found = next;
      return;
    }
    // Una búsqueda pedida sustituye a lo que decía el aviso.
    if (next.state === "checking") this.found = null;
    this.status = next;
  }

  /** Del aviso al diálogo, con las novedades y el botón de instalar. */
  open(): void {
    this.status = this.found;
  }
}

export const updates = new Updates();
