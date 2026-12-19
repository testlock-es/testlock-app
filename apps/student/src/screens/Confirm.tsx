import { createPortal } from "react-dom";
import { useEffect, useRef } from "react";
import { HoldButton } from "./motion";

/** Diálogo de confirmación con el aspecto de la app (en lugar del cuadro nativo del sistema). */
export function ConfirmDialog({
  open,
  title,
  children,
  confirm,
  cancel = "Cancelar",
  danger,
  hold,
  onAnswer,
}: {
  open: boolean;
  title: string;
  children?: React.ReactNode;
  confirm: string;
  cancel?: string;
  danger?: boolean;
  /** Hay que mantener pulsado el botón de confirmar (para lo que no tiene vuelta atrás). */
  hold?: boolean;
  onAnswer: (ok: boolean) => void;
}) {
  const cancelRef = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!open) return;
    cancelRef.current?.focus();
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onAnswer(false);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onAnswer]);
  if (!open) return null;
  return createPortal(
    <div className="sheet-backdrop" onClick={() => onAnswer(false)}>
      <div className="sheet confirm" role="alertdialog" aria-modal="true" aria-labelledby="confirm-title" onClick={(e) => e.stopPropagation()}>
        <div className="confirm-body">
          <h2 id="confirm-title">{title}</h2>
          {children}
        </div>
        <div className="confirm-actions">
          <button ref={cancelRef} type="button" className="btn btn-secondary" onClick={() => onAnswer(false)}>{cancel}</button>
          {hold ? (
            <HoldButton className={`btn ${danger ? "btn-danger-solid" : "btn-primary"}`} onConfirm={() => onAnswer(true)}>{confirm}</HoldButton>
          ) : (
            <button type="button" className={`btn ${danger ? "btn-danger-solid" : "btn-primary"}`} onClick={() => onAnswer(true)}>{confirm}</button>
          )}
        </div>
      </div>
    </div>,
    document.body,
  );
}