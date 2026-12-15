// Actualizaciones de la app. En Windows y macOS se descargan e instalan desde la propia app
// (paquete firmado con la clave de actualizaciones). En Linux la app va en un .deb/.rpm con el
// servicio del sistema, así que solo se avisa de que hay una versión nueva.
// Nunca durante un examen: la app solo lo comprueba en la pantalla de entrada.
import { check } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";

export interface UpdateInfo {
  version: string;
  /** null: no se puede instalar desde la app (Linux); hay que descargarla de la web. */
  install: ((onProgress: (fraction: number | null) => void) => Promise<void>) | null;
}

/** ¿Es `a` una versión posterior a `b`? (semver sencillo: 1.2.3, sin sufijos) */
export function isNewer(a: string, b: string) {
  const pa = a.replace(/^v/, "").split(/[.-]/).map((n) => parseInt(n, 10) || 0);
  const pb = b.replace(/^v/, "").split(/[.-]/).map((n) => parseInt(n, 10) || 0);
  for (let i = 0; i < 3; i++) {
    if ((pa[i] ?? 0) !== (pb[i] ?? 0)) return (pa[i] ?? 0) > (pb[i] ?? 0);
  }
  return false;
}

export async function appVersion(): Promise<string | null> {
  try {
    return await getVersion();
  } catch {
    return null;
  }
}

export async function findUpdate(): Promise<UpdateInfo | null> {
  try {
    const update = await check();
    if (!update) return null;
    return {
      version: update.version,
      install: async (onProgress) => {
        let total = 0;
        let done = 0;
        await update.downloadAndInstall((ev) => {
          if (ev.event === "Started") total = ev.data.contentLength ?? 0;
          else if (ev.event === "Progress") {
            done += ev.data.chunkLength;
            onProgress(total ? Math.min(1, done / total) : null);
          } else if (ev.event === "Finished") onProgress(1);
        });
        await relaunch();
      },
    };
  } catch {
    // Sin paquete para este sistema (Linux) o sin conexión: solo avisar si hay una versión nueva.
    try {
      const [latest, current] = await Promise.all([invoke<string | null>("latest_version"), getVersion()]);
      return latest && isNewer(latest, current) ? { version: latest, install: null } : null;
    } catch {
      return null;
    }
  }
}
