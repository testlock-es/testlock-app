import type { ReactNode } from "react";

export function Logo() {
  return (
    <div className="logo">
      <svg width="24" height="24" viewBox="0 0 512 512" aria-hidden="true">
        <rect width="512" height="512" rx="112" fill="currentColor" />
        <path d="M140 240a116 116 0 0 1 232 0" fill="none" stroke="#fff" strokeWidth="48" strokeLinecap="round" />
        <rect x="232" y="216" width="48" height="196" rx="24" fill="#fff" />
      </svg>
      <span>TestLock</span>
    </div>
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
  busy?: boolean;
  disabled?: boolean;
  type?: "button" | "submit";
}) {
  const { variant = "primary", busy, disabled, type = "button" } = props;
  return (
    <button type={type} className={`btn btn-${variant}`} onClick={props.onClick} disabled={disabled || busy}>
      {busy ? <span className="btn-spinner" aria-hidden="true" /> : null}
      <span>{props.children}</span>
    </button>
  );
}
