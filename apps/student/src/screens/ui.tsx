import type { ReactNode } from "react";

export function Logo() {
  return (
    <div className="logo">
      <svg width="26" height="26" viewBox="0 0 512 512" aria-hidden="true">
        <rect width="512" height="512" rx="112" fill="currentColor" />
        <path d="M140 240a116 116 0 0 1 232 0" fill="none" stroke="#fff" strokeWidth="48" strokeLinecap="round" />
        <rect x="232" y="216" width="48" height="196" rx="24" fill="#fff" />
      </svg>
      <span>
        Test<b>Lock</b>
      </span>
    </div>
  );
}

const ICONS = {
  arrow: <path d="M5 12h13M13 7l5 5-5 5" />,
  globe: <><circle cx="12" cy="12" r="8.5" /><path d="M3.5 12h17M12 3.5c2.4 2.5 3.5 5.3 3.5 8.5s-1.1 6-3.5 8.5c-2.4-2.5-3.5-5.3-3.5-8.5s1.1-6 3.5-8.5z" /></>,
  file: <><path d="M14 3.5H7.5A1.5 1.5 0 0 0 6 5v14a1.5 1.5 0 0 0 1.5 1.5h9A1.5 1.5 0 0 0 18 19V7.5z" /><path d="M14 3.5v4h4M9.5 13l2 2 3.5-3.5" /></>,
  folder: <path d="M3.5 7A1.5 1.5 0 0 1 5 5.5h4l2 2h8A1.5 1.5 0 0 1 20.5 9v8.5A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5z" />,
  shield: <><path d="M12 3.5l7 2.6v5.4c0 4.4-3 7.6-7 9-4-1.4-7-4.6-7-9V6.1z" /><path d="M9 12l2.2 2.2L15.5 10" /></>,
  record: <><rect x="5" y="3.5" width="14" height="17" rx="2" /><path d="M9 8h6M9 12h6M9 16h3.5" /></>,
  restore: <><path d="M4.5 12a7.5 7.5 0 1 0 2.2-5.3" /><path d="M4.5 4.5v4h4" /></>,
  save: <><path d="M12 4v10M7.5 10l4.5 4.5 4.5-4.5M5 19.5h14" /></>,
  stop: <><circle cx="12" cy="12" r="8.5" /><rect x="9" y="9" width="6" height="6" rx="1" /></>,
  alert: <><path d="M12 4l8.5 15h-17z" /><path d="M12 10v4M12 16.8v.2" /></>,
  refresh: <><path d="M19.5 12a7.5 7.5 0 1 1-2.2-5.3" /><path d="M19.5 4.5v4h-4" /></>,
  info: <><circle cx="12" cy="12" r="8.5" /><path d="M12 11v5.5M12 7.8v.2" /></>,
} as const;

export type IconName = keyof typeof ICONS;

export function Icon({ name }: { name: IconName }) {
  return (
    <svg viewBox="0 0 24 24" aria-hidden="true">
      {ICONS[name]}
    </svg>
  );
}

export function Card({ children, className = "" }: { children: ReactNode; className?: string }) {
  return <section className={`card ${className}`}>{children}</section>;
}

export function ErrorNote({ text }: { text: string | null }) {
  if (!text) return null;
  return (
    <p className="error" role="alert">
      {text}
    </p>
  );
}

export function Chip({ tone, children }: { tone: "ok" | "warn" | "bad" | "neutral"; children: ReactNode }) {
  return (
    <span className={`chip chip-${tone}`}>
      <i />
      {children}
    </span>
  );
}

export function Button(props: {
  children: ReactNode;
  onClick?: () => void;
  variant?: "primary" | "secondary" | "danger" | "ghost";
  icon?: IconName;
  iconAfter?: IconName;
  block?: boolean;
  large?: boolean;
  busy?: boolean;
  disabled?: boolean;
  type?: "button" | "submit";
}) {
  const { variant = "primary", busy, disabled, type = "button", icon, iconAfter, block, large } = props;
  const cls = ["btn", `btn-${variant}`, block ? "btn-block" : "", large ? "btn-lg" : ""].filter(Boolean).join(" ");
  return (
    <button type={type} className={cls} onClick={props.onClick} disabled={disabled || busy}>
      {busy ? <span className="btn-spinner" aria-hidden="true" /> : icon ? <Icon name={icon} /> : null}
      <span>{props.children}</span>
      {!busy && iconAfter ? <Icon name={iconAfter} /> : null}
    </button>
  );
}
