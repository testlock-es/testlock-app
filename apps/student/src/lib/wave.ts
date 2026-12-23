/**
 * Cambia el tema con la misma onda que la web: un círculo de borde ondulado que nace en el botón
 * pulsado, crece deprisa y se calma al cubrir la ventana. Usa View Transitions; donde no las hay
 * (el WebKit de macOS anterior a Safari 18), la onda es del color de fondo nuevo (`to`) y, al cubrir
 * la ventana, se desvanece sobre la interfaz ya con el tema nuevo. Con «reducir movimiento», el
 * cambio es inmediato. `change` debe dejar el DOM ya con el tema nuevo.
 */
export function paintTheme(from: Element | { x: number; y: number } | null, change: () => void, to?: string) {
  const doc = document as Document & { startViewTransition?: (cb: () => void) => { ready: Promise<void>; finished: Promise<void> } };
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  if (still || !from || (!doc.startViewTransition && !to)) {
    change();
    return;
  }
  let x: number, y: number;
  if (from instanceof Element) {
    const box = from.getBoundingClientRect();
    x = box.left + box.width / 2;
    y = box.top + box.height / 2;
  } else ({ x, y } = from);
  const far = Math.hypot(Math.max(x, innerWidth - x), Math.max(y, innerHeight - y));
  const frames: Keyframe[] = [];
  const F = 36;
  for (let f = 0; f <= F; f++) {
    const t = f / F;
    const grow = 1 - Math.pow(1 - t, 3); // rápido al salir, suave al llegar
    const r = grow * (far + 90);
    const amp = Math.sin(Math.PI * Math.min(1, t * 1.15)) * (10 + r * 0.035); // las ondas crecen y se calman
    frames.push({ clipPath: blob(x, y, r, amp, t * 8) });
  }
  const root = document.documentElement;
  if (!doc.startViewTransition) {
    coverWave(frames, to!, change);
    return;
  }
  root.classList.add("theme-painting");
  const vt = doc.startViewTransition(change);
  vt.ready
    .then(() => root.animate(frames, { duration: 900, easing: "linear", pseudoElement: "::view-transition-new(root)" }))
    .catch(() => {});
  vt.finished.finally(() => root.classList.remove("theme-painting"));
}

/** Alternativa sin View Transitions: una capa del color nuevo crece con la onda, se cambia el tema
 *  debajo y la capa se desvanece. */
function coverWave(frames: Keyframe[], color: string, change: () => void) {
  const layer = document.createElement("div");
  layer.setAttribute("aria-hidden", "true");
  layer.style.cssText = `position:fixed;inset:0;z-index:2147483647;pointer-events:none;background:${color};`;
  const first = String(frames[0].clipPath);
  layer.style.setProperty("clip-path", first);
  layer.style.setProperty("-webkit-clip-path", first);
  document.body.appendChild(layer);
  const both = frames.map((f) => ({ clipPath: f.clipPath, webkitClipPath: f.clipPath }) as Keyframe);
  let done = false;
  const finish = () => {
    if (done) return;
    done = true;
    const root = document.documentElement;
    root.classList.add("theme-painting");
    change();
    requestAnimationFrame(() => {
      root.classList.remove("theme-painting");
      const fade = layer.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 320, easing: "cubic-bezier(0.2, 0.7, 0.2, 1)", fill: "forwards" });
      fade.finished.catch(() => {}).finally(() => layer.remove());
    });
  };
  try {
    const grow = layer.animate(both, { duration: 760, easing: "linear", fill: "forwards" });
    grow.finished.then(finish, finish);
  } catch {
    finish();
  }
  // Por si la animación no llega a terminar (ventana oculta…).
  setTimeout(finish, 1400);
}

/** Un círculo de 120 puntos cuyo borde ondula: radio r, ondas de altura amp, desfasadas según phase. */
function blob(x: number, y: number, r: number, amp: number, phase: number) {
  const N = 120;
  const pts: string[] = [];
  for (let i = 0; i < N; i++) {
    const a = (i / N) * Math.PI * 2;
    const rr = Math.max(0, r + amp * (Math.sin(7 * a + phase) * 0.7 + Math.sin(11 * a - phase * 1.6) * 0.3));
    pts.push(`${(x + rr * Math.cos(a)).toFixed(1)}px ${(y + rr * Math.sin(a)).toFixed(1)}px`);
  }
  return `polygon(${pts.join(",")})`;
}
