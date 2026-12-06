import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// Opciones pensadas para `tauri dev` / `tauri build`.
export default defineConfig({
  plugins: [svelte()],
  // No tapar los errores de Rust en la consola.
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: "127.0.0.1",
    watch: { ignored: ["**/src-tauri/**"] },
  },
  build: {
    target: "es2022",
    // Sin source maps en el paquete final.
    sourcemap: false,
  },
});
