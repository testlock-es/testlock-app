// Piezas de interacción con movimiento: esqueletos de carga, botón de mantener pulsado y botón que
// se convierte en barra de progreso. Todas respetan «reducir movimiento» (prefers-reduced-motion).
import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";

/** Bloque de esqueleto: ocupa el sitio del contenido mientras llega. */
export function Sk({ w, h = 12, r, style, className = "" }: { w?: number | string; h?: number | string; r?: number; style?: CSSProperties; className?: string }) {
  return <span className={`sk ${className}`} aria-hidden="true" style={{ width: w, height: h, borderRadius: r, ...style }} />;
}

/** Pantalla de carga de la app: la forma de la pantalla de entrada, sin ruedas de carga. */
export function LoadingSkeleton() {
  return (
    <div className="join sk-screen" role="status" aria-label="Cargando">
      <aside className="join-side">
        <svg className="join-lock" viewBox="92 100 328 340" aria-hidden="true">
          <path d="M140 240a116 116 0 0 1 232 0" />
          <rect x="232" y="216" width="48" height="220" rx="24" />
        </svg>
        <div className="join-pitch">
          <Sk className="sk-on-brand" w="80%" h={30} r={10} />
          <Sk className="sk-on-brand" w="52%" h={30} r={10} style={{ marginTop: 10 }} />
          <div className="sk-facts">
            {[72, 64, 78].map((w) => (
              <span key={w}><Sk className="sk-on-brand" w={34} h={34} r={10} /><Sk className="sk-on-brand" w={`${w}%`} h={11} /></span>
            ))}
          </div>
        </div>
      </aside>
      <section className="join-main">
        <div className="join-form">
          <Sk w={96} h={11} />
          <Sk w="58%" h={28} r={9} style={{ marginTop: 12 }} />
          <Sk w="86%" h={12} style={{ marginTop: 12 }} />
          <div className="stack" style={{ marginTop: 26 }}>
            <div className="sk-field"><Sk w={120} h={11} /><Sk w="100%" h={48} r={12} /></div>
            <div className="sk-field"><Sk w={112} h={11} /><Sk w="100%" h={48} r={12} /></div>
            <Sk w="100%" h={54} r={14} style={{ marginTop: 6 }} />
          </div>
        </div>
      </section>
    </div>
  );
}

/**
 * Mantener pulsado para confirmar: el botón se rellena mientras se mantiene pulsado (ratón, dedo,
 * Intro o Espacio) y solo actúa al llenarse. Si se suelta antes, se vacía.
 */
export function HoldButton({
  children,
  onConfirm,
  ms = 1100,
  className = "btn btn-danger-solid",
  hint = "Mantén pulsado",
}: {
  children: ReactNode;
  onConfirm: () => void;
  ms?: number;
  className?: string;
  hint?: string;
}) {
  const [k, setK] = useState(0);
  const [held, setHeld] = useState(false);
  const raf = useRef(0);
  const from = useRef(0);
  const start = useRef(0);
  const done = useRef(false);
  const kRef = useRef(0);
  kRef.current = k;

  const run = (target: 0 | 1) => {
    cancelAnimationFrame(raf.current);
    from.current = kRef.current;
    start.current = performance.now();
    // Se llena en `ms`; al soltar se vacía tres veces más rápido.
    const total = target === 1 ? ms * (1 - from.current) : (ms / 3) * from.current;
    const step = (now: number) => {
      const t = total <= 0 ? 1 : Math.min(1, (now - start.current) / total);
      const v = from.current + (target - from.current) * t;
      setK(v);
      if (t < 1) raf.current = requestAnimationFrame(step);
      else if (target === 1 && !done.current) {
        done.current = true;
        navigator.vibrate?.(12);
        onConfirm();
      }
    };
    raf.current = requestAnimationFrame(step);
  };
  const press = () => {
    if (done.current) return;
    setHeld(true);
    run(1);
  };
  const release = () => {
    setHeld(false);
    if (!done.current) run(0);
  };
  useEffect(() => () => cancelAnimationFrame(raf.current), []);

  return (
    <button
      type="button"
      className={`${className} hold${held ? " held" : ""}${k >= 1 ? " filled" : ""}`}
      style={{ "--hold": k } as CSSProperties}
      onPointerDown={(e) => { if (e.button !== 0) return; try { e.currentTarget.setPointerCapture(e.pointerId); } catch { /* sin captura: basta con soltar encima */ } press(); }}
      onPointerUp={release}
      onPointerCancel={release}
      onKeyDown={(e) => { if ((e.key === "Enter" || e.key === " ") && !e.repeat) { e.preventDefault(); press(); } }}
      onKeyUp={(e) => { if (e.key === "Enter" || e.key === " ") release(); }}
      onBlur={release}
      onContextMenu={(e) => e.preventDefault()}
      title={hint}
    >
      <span className="hold-fill" aria-hidden="true" />
      <span className="hold-label">{children}</span>
      <span className="hold-hint">{k > 0 && k < 1 ? hint : ""}</span>
    </button>
  );
}

/**
 * Botón que, al pulsarlo, se transforma en una barra de progreso con el porcentaje (y vuelve a ser
 * botón si la tarea falla). `progress`: undefined = botón; null = trabajando sin porcentaje; 0…1.
 */
export function ProgressButton({
  children,
  progress,
  onClick,
  working = "Descargando",
  className = "btn btn-secondary",
}: {
  children: ReactNode;
  progress: number | null | undefined;
  onClick: () => void;
  working?: string;
  className?: string;
}) {
  const active = progress !== undefined;
  const pct = progress == null ? null : Math.round(progress * 100);
  return (
    <button
      type="button"
      className={`${className} to-progress${active ? " is-progress" : ""}`}
      onClick={active ? undefined : onClick}
      aria-disabled={active || undefined}
      aria-live="polite"
      style={{ "--k": progress ?? 0 } as CSSProperties}
    >
      <span className="tp-label">{children}</span>
      <span className="tp-track" aria-hidden="true"><i className={progress === null ? "busy" : ""} /></span>
      <span className="tp-text">{active ? (pct === null ? `${working}…` : `${pct} %`) : ""}</span>
    </button>
  );
}
