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
        "@tauri-apps/api/app": fileURLToPath(new URL("./demo/app-mock.ts", import.meta.url)),
        "@tauri-apps/api/event": fileURLToPath(new URL("./demo/event-mock.ts", import.meta.url)),
        "@tauri-apps/api/window": fileURLToPath(new URL("./demo/window-mock.ts", import.meta.url)),
        "@tauri-apps/plugin-updater": fileURLToPath(new URL("./demo/updater-mock.ts", import.meta.url)),
        "@tauri-apps/plugin-process": fileURLToPath(new URL("./demo/process-mock.ts", import.meta.url)),
      },
    },
    server: { port: 1421, strictPort: true },
  }),
);