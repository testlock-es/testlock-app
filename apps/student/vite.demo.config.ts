// Modo demo: la interfaz en el navegador, sin Tauri ni el servicio local (para revisar el diseño y hacer capturas).
import { defineConfig, mergeConfig } from "vite";
import { fileURLToPath } from "node:url";
import base from "./vite.config";

export default mergeConfig(
  base,
  defineConfig({
    resolve: {
      alias: {
        "@tauri-apps/api/core": fileURLToPath(new URL("./demo/tauri-mock.ts", import.meta.url)),
        "@tauri-apps/plugin-dialog": fileURLToPath(new URL("./demo/dialog-mock.ts", import.meta.url)),
      },
    },
    server: { port: 1421, strictPort: true },
  }),
);