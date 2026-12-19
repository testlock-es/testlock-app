/**
 * Cambia el tema con la misma onda que la web: un círculo de borde ondulado que nace en el botón
 * pulsado, crece deprisa y se calma al cubrir la ventana. Usa View Transitions; sin ellas, o con
 * «reducir movimiento», el cambio es inmediato. `change` debe dejar el DOM ya con el tema nuevo.
 */
export function paintTheme(from: Element | { x: number; y: number } | null, change: () => void) {
  const doc = document as Document & { startViewTransition?: (cb: () => void) => { ready: Promise<void>; finished: Promise<void> } };
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  if (!doc.startViewTransition || still || !from) {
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
  root.classList.add("theme-painting");
  const vt = doc.startViewTransition(change);
  vt.ready
    .then(() => root.animate(frames, { duration: 900, easing: "linear", pseudoElement: "::view-transition-new(root)" }))
    .catch(() => {});
  vt.finished.finally(() => root.classList.remove("theme-painting"));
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
