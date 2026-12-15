import { useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import { agent, type AgentStatus, errorText } from "../lib/agent";
import { Button, Card, Chip, ErrorNote } from "./ui";

const REASONS: Record<string, string> = {
  student: "Has terminado el examen.",
  time: "El tiempo del examen ha terminado.",
  server: "El examen se ha cerrado desde el servidor.",
  vm_blocked: "Este examen no permite máquinas virtuales.",
};

export function Finished({ status, onDone }: { status: AgentStatus; onDone: () => void }) {
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const pending = status.pending_events;

  async function saveLog() {
    setError(null);
    try {
      const path = await save({ defaultPath: "Registro TestLock.json", filters: [{ name: "JSON", extensions: ["json"] }] });
      if (!path) return;
      const log = await agent.log();
      await agent.saveText(path, JSON.stringify(log, null, 2));
      setSaved(true);
      if (!log.seal) setError("Copia guardada, pero sin sello del servidor (¿sin conexión?): el profesorado no podrá comprobarla. Vuelve a guardarla cuando tengas internet.");
    } catch (e) {
      setError(errorText(e));
    }
  }

  return (
    <Card className="done enter">
      <svg className="check" viewBox="0 0 72 72" aria-hidden="true">
        <circle cx="36" cy="36" r="34" />
        <path d="M24 37l8 8 16-17" />
      </svg>
      <h1>Examen terminado</h1>
      <p className="lead">{REASONS[status.finish_reason ?? ""] ?? "La sesión ha finalizado."}</p>
      <p className="muted">Tu ordenador ya no tiene restricciones.</p>
      {pending > 0 ? (
        <Chip tone="warn">Quedan {pending} registros por enviar. Mantén la conexión unos minutos.</Chip>
      ) : (
        <Chip tone="ok">Todo el registro se ha enviado</Chip>
      )}
      <ErrorNote text={error} />
      <div className="row">
        <Button variant="secondary" onClick={saveLog} icon="save">
          {saved ? "Registro guardado" : "Guardar copia del registro"}
        </Button>
        <Button onClick={onDone}>Volver al inicio</Button>
      </div>
    </Card>
  );
}