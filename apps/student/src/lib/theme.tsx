import { useEffect, useState, type CSSProperties } from "react";
import { flushSync } from "react-dom";
import { paintTheme } from "./wave";

/** Tema de la interfaz: el del sistema, o claro u oscuro elegido a mano (se recuerda). */
export type Theme = "system" | "light" | "dark";
const KEY = "testlock-theme";

function stored(): Theme {
  const v = localStorage.getItem(KEY);
  return v === "light" || v === "dark" ? v : "system";
}

function apply(t: Theme) {
  if (t === "system") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = t;
}

/** Claro u oscuro, tal y como se ve ahora («automático» depende del sistema). */
function visible(t: Theme): "light" | "dark" {
  if (t !== "system") return t;
  return matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}

/** Color de fondo de un tema (para la onda donde no hay View Transitions). */
function background(mode: "light" | "dark"): string {
  const root = document.documentElement;
  const before = root.dataset.theme;
  root.dataset.theme = mode;
  const bg = getComputedStyle(root).getPropertyValue("--bg").trim();
  if (before) root.dataset.theme = before;
  else delete root.dataset.theme;
  return bg || (mode === "dark" ? "#0d1014" : "#f6f7f9");
}

/** Llamar antes de pintar para no ver un destello del otro tema. */
export function applyStoredTheme() {
  apply(stored());
}

const ICONS: Record<Theme, JSX.Element> = {
  light: (
    <svg viewBox="0 0 20 20" aria-hidden="true"><circle cx="10" cy="10" r="3.5" /><path d="M10 2v2M10 16v2M2 10h2M16 10h2M4.3 4.3l1.4 1.4M14.3 14.3l1.4 1.4M4.3 15.7l1.4-1.4M14.3 5.7l1.4-1.4" /></svg>
  ),
  system: (
    <svg viewBox="0 0 20 20" aria-hidden="true"><rect x="2.5" y="3.5" width="15" height="10" rx="1.5" /><path d="M7 17h6M10 13.5V17" /></svg>
  ),
  dark: (
    <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M16 12.5A6.5 6.5 0 0 1 7.5 4a6.5 6.5 0 1 0 8.5 8.5z" /></svg>
  ),
};
const ORDER: Theme[] = ["light", "system", "dark"];
const LABELS: Record<Theme, string> = { light: "Claro", system: "Automático (como el sistema)", dark: "Oscuro" };

/** Selector compacto de tema: claro · automático · oscuro. */
export function ThemeToggle({ className = "" }: { className?: string }) {
  const [theme, setTheme] = useState<Theme>(stored);
  useEffect(() => {
    apply(theme);
    if (theme === "system") localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, theme);
  }, [theme]);
  // Si el tema que se ve cambia, con la onda; si no (p. ej. de oscuro a automático en oscuro), sin ella.
  const pick = (t: Theme, from: Element) => {
    if (t === theme) return;
    if (visible(t) === visible(theme)) { setTheme(t); return; }
    paintTheme(from, () => { apply(t); flushSync(() => setTheme(t)); }, background(visible(t)));
  };
  return (
    <div className={`theme-toggle ${className}`} role="radiogroup" aria-label="Tema" style={{ "--i": ORDER.indexOf(theme) } as CSSProperties}>
      <span className="glide" aria-hidden="true" />
      {ORDER.map((t) => (
        <button key={t} type="button" role="radio" aria-checked={theme === t} className={theme === t ? "on" : ""} title={LABELS[t]} aria-label={LABELS[t]} onClick={(e) => pick(t, e.currentTarget)}>
          {ICONS[t]}
        </button>
      ))}
    </div>
  );
}