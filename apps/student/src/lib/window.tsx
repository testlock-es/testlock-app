// Barra superior propia: la ventana no tiene bordes del sistema. Se arrastra desde la barra
// (doble clic para maximizar) y lleva sus propios botones de minimizar, maximizar y cerrar.
import { useEffect, useState, type ReactNode } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";

const isMac = typeof navigator !== "undefined" && /Mac/.test(navigator.userAgent);

function win() {
  try {
    return getCurrentWindow();
  } catch {
    return null; // fuera de Tauri (modo demo)
  }
}

export function TitleBar({ children }: { children: ReactNode }) {
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    const w = win();
    if (!w) return;
    let off: (() => void) | undefined;
    const sync = () => w.isMaximized().then(setMaximized).catch(() => {});
    sync();
    w.onResized(sync).then((fn) => (off = fn)).catch(() => {});
    return () => off?.();
  }, []);

  const close = (
    <button key="close" type="button" className="win-btn win-close" aria-label="Cerrar" title="Cerrar" onClick={() => win()?.close()}>
      <svg viewBox="0 0 12 12" aria-hidden="true"><path d="M3 3l6 6M9 3l-6 6" /></svg>
    </button>
  );
  const min = (
    <button key="min" type="button" className="win-btn win-min" aria-label="Minimizar" title="Minimizar" onClick={() => win()?.minimize()}>
      <svg viewBox="0 0 12 12" aria-hidden="true"><path d="M2.5 6h7" /></svg>
    </button>
  );
  const max = (
    <button key="max" type="button" className="win-btn win-max" aria-label={maximized ? "Restaurar" : "Maximizar"} title={maximized ? "Restaurar" : "Maximizar"} onClick={() => win()?.toggleMaximize()}>
      {maximized ? (
        <svg viewBox="0 0 12 12" aria-hidden="true"><path d="M4.5 2.5h5v5M2.5 4.5h5v5h-5z" /></svg>
      ) : (
        <svg viewBox="0 0 12 12" aria-hidden="true"><rect x="2.5" y="2.5" width="7" height="7" rx="1.2" /></svg>
      )}
    </button>
  );
  // macOS: cerrar, minimizar y maximizar a la izquierda; Windows y Linux: a la derecha, cerrar al final.
  const controls = <div className={`win-controls${isMac ? " mac" : ""}`}>{isMac ? [close, min, max] : [min, max, close]}</div>;
  return (
    <header className={`titlebar${isMac ? " mac" : ""}`} data-tauri-drag-region>
      {isMac && controls}
      {children}
      {!isMac && controls}
    </header>
  );
}
