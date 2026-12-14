import { useEffect, useRef, useState } from "react";
import { ask, open, save } from "@tauri-apps/plugin-dialog";
import { agent, type AgentStatus, type InventoryItem, errorText } from "../lib/agent";
import { formatClock, formatDuration, useNow } from "../lib/time";
import { Button, Card, Chip, ErrorNote } from "./ui";

function joinPath(dir: string, name: string) {
  const sep = dir.includes("\\") ? "\\" : "/";
  return dir.endsWith(sep) ? dir + name : dir + sep + name;
}

function formatSize(n: number) {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(0)} KB`;
  return `${(n / 1024 / 1024).toFixed(1)} MB`;
}

export function Exam({ status, onChange }: { status: AgentStatus; onChange: () => void }) {
  const now = useNow();
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [inventory, setInventory] = useState<InventoryItem[] | null>(null);
  const lastVersion = useRef(status.config_version);

  const starts = status.starts_at ? Date.parse(status.starts_at) : null;
  const ends = status.ends_at ? Date.parse(status.ends_at) : null;
  const beforeStart = starts !== null && now < starts;
  const remaining = ends !== null ? ends - now : null;
  const paper = status.mode === "paper";

  // Aviso discreto cuando el profesor cambia la configuración en directo.
  useEffect(() => {
    if (lastVersion.current !== null && status.config_version !== lastVersion.current) {
      setNotice("Tu profesor ha actualizado la configuración del examen.");
      const t = setTimeout(() => setNotice(null), 6000);
      lastVersion.current = status.config_version;
      return () => clearTimeout(t);
    }
    lastVersion.current = status.config_version;
  }, [status.config_version]);

  useEffect(() => {
    if (paper) void refreshInventory();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [paper]);

  async function run(label: string, fn: () => Promise<void>) {
    setBusy(label);
    setError(null);
    try {
      await fn();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  }

  async function refreshInventory() {
    try {
      setInventory(await agent.inventory());
    } catch (e) {
      setError(errorText(e));
    }
  }

  const openBrowser = () => run("browser", () => agent.openBrowser());

  const prepareSubmission = () =>
    run("receipt", async () => {
      const picked = await open({ multiple: true, directory: false, title: "Elige los archivos que vas a entregar" });
      if (!picked) return;
      const paths = Array.isArray(picked) ? picked : [picked];
      const receipt = await agent.receipt(paths);
      const dir = status.exam_folder ?? (await agent.systemUser()).home;
      const target = joinPath(dir, "Justificante TestLock.json");
      await agent.saveText(target, JSON.stringify(receipt, null, 2));
      setNotice(`Justificante guardado en ${target}. Adjúntalo en PoliformaT junto con tu entrega.`);
    });

  const saveLog = () =>
    run("log", async () => {
      const path = await save({ defaultPath: "Registro TestLock.json", filters: [{ name: "JSON", extensions: ["json"] }] });
      if (!path) return;
      const log = await agent.log();
      await agent.saveText(path, JSON.stringify(log, null, 2));
      setNotice(log.seal ? "Copia del registro guardada y sellada por el servidor." : "Copia guardada, pero sin sello del servidor (¿sin conexión?). Vuelve a guardarla cuando tengas internet.");
    });

  const finish = () =>
    run("finish", async () => {
      const ok = await ask("¿Seguro que quieres terminar? Asegúrate de haber entregado el examen en PoliformaT.", {
        title: "Terminar examen",
        kind: "warning",
        okLabel: "Terminar",
        cancelLabel: "Seguir",
      });
      if (!ok) return;
      await agent.finish();
      onChange();
    });

  return (
    <div className="exam enter">
      <Card>
        <div className="exam-head">
          <div>
            <p className="eyebrow">{paper ? "Examen en papel con apuntes" : "Examen en PoliformaT"}</p>
            <h1>{status.exam_title ?? "Examen"}</h1>
            <p className="muted">
              {formatClock(status.starts_at)} – {formatClock(status.ends_at)}
            </p>
          </div>
          <div className={`timer ${remaining !== null && remaining < 5 * 60_000 && !beforeStart ? "timer-low" : ""}`}>
            <span className="timer-label">{beforeStart ? "Empieza en" : "Queda"}</span>
            <span className="timer-value">
              {beforeStart && starts ? formatDuration(starts - now) : remaining !== null ? formatDuration(remaining) : "--:--"}
            </span>
          </div>
        </div>

        <div className="chips">
          {status.online ? <Chip tone="ok">Conectado</Chip> : <Chip tone="warn">Sin conexión, se guarda todo y se enviará</Chip>}
          {status.firewall_engaged ? <Chip tone="ok">Red restringida</Chip> : <Chip tone="bad">Red sin restringir</Chip>}
          {status.pending_events > 0 && <Chip tone="neutral">{status.pending_events} por enviar</Chip>}
        </div>

        {notice && (
          <p className="notice" role="status">
            {notice}
          </p>
        )}
        <ErrorNote text={error ?? status.last_error} />
      </Card>

      {!paper && (
        <Card>
          <h2>Examen</h2>
          <p className="muted">Abre PoliformaT desde aquí. Las entregas que hagas quedan registradas en este dispositivo.</p>
          <div className="row">
            <Button onClick={openBrowser} busy={busy === "browser"} disabled={beforeStart}>
              Abrir PoliformaT
            </Button>
            <Button variant="secondary" onClick={prepareSubmission} busy={busy === "receipt"}>
              Preparar entrega
            </Button>
          </div>
          <p className="hint">
            «Preparar entrega» crea un justificante firmado con las huellas de tus archivos. Adjúntalo en la entrega junto con tu
            trabajo.
          </p>
        </Card>
      )}

      {paper && (
        <Card>
          <h2>Tus apuntes</h2>
          <p className="muted">
            Solo puedes abrir los archivos de la carpeta del examen
            {status.exam_folder ? (
              <>
                : <code>{status.exam_folder}</code>
              </>
            ) : (
              "."
            )}
          </p>
          {inventory && inventory.length > 0 ? (
            <ul className="files">
              {inventory.map((f) => (
                <li key={f.path}>
                  <span className="file-name">{f.name}</span>
                  <span className="muted">{formatSize(f.size)}</span>
                </li>
              ))}
            </ul>
          ) : (
            <p className="hint">La carpeta está vacía. Copia ahí los apuntes permitidos antes de empezar.</p>
          )}
          <Button variant="ghost" onClick={refreshInventory}>
            Actualizar lista
          </Button>
        </Card>
      )}

      <div className="row row-end">
        <Button variant="ghost" onClick={saveLog} busy={busy === "log"}>
          Guardar registro
        </Button>
        <Button variant="danger" onClick={finish} busy={busy === "finish"}>
          Terminar examen
        </Button>
      </div>
    </div>
  );
}
