import { useEffect, useState, type CSSProperties } from "react";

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
  return (
    <div className={`theme-toggle ${className}`} role="radiogroup" aria-label="Tema" style={{ "--i": ORDER.indexOf(theme) } as CSSProperties}>
      <span className="glide" aria-hidden="true" />
      {ORDER.map((t) => (
        <button key={t} type="button" role="radio" aria-checked={theme === t} className={theme === t ? "on" : ""} title={LABELS[t]} aria-label={LABELS[t]} onClick={() => setTheme(t)}>
          {ICONS[t]}
        </button>
      ))}
    </div>
  );
}