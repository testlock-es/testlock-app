import { useCallback, useEffect, useRef, useState, type CSSProperties } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { ConfirmDialog } from "./Confirm";
import { listen } from "@tauri-apps/api/event";
import { agent, type AgentStatus, type InventoryItem, errorText } from "../lib/agent";
import { formatClock, formatDuration, useNow } from "../lib/time";
import { Button, Card, Chip, ErrorNote, Icon } from "./ui";
import { GuideDialog } from "./Guide";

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
  // Avisos del vigilante de ventanas (programas cerrados, navegadores reiniciados).
  useEffect(() => {
    let stop: (() => void) | undefined;
    let timer: ReturnType<typeof setTimeout> | undefined;
    void listen<string>("guard-notice", (e) => {
      setNotice(e.payload);
      clearTimeout(timer);
      timer = setTimeout(() => setNotice(null), 8000);
    }).then((u) => (stop = u));
    return () => { stop?.(); clearTimeout(timer); };
  }, []);
  const [busy, setBusy] = useState<string | null>(null);
  const [inventory, setInventory] = useState<InventoryItem[] | null>(null);
  const lastVersion = useRef(status.config_version);
  // Las normas se enseñan solas la primera vez que se entra en cada examen.
  const guideKey = `testlock-guide-${status.session_id ?? "x"}`;
  const [guide, setGuide] = useState(() => {
    try {
      return localStorage.getItem(guideKey) === null;
    } catch {
      return false;
    }
  });
  const closeGuide = () => {
    setGuide(false);
    try {
      localStorage.setItem(guideKey, "1");
    } catch {
      /* sin almacenamiento: se volverá a mostrar */
    }
  };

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
  const reloadBrowser = () => run("reload", () => agent.reloadBrowser());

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

  const [asking, setAsking] = useState(false);
  const finish = () => setAsking(true);
  const answerFinish = useCallback(
    (ok: boolean) => {
      setAsking(false);
      if (!ok) return;
      void run("finish", async () => {
        await agent.finish();
        onChange();
      });
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [onChange],
  );

  const total = starts !== null && ends !== null ? ends - starts : null;
  const elapsed = beforeStart || total === null || remaining === null ? 0 : Math.min(1, Math.max(0, 1 - remaining / total));
  const low = remaining !== null && remaining < 5 * 60_000 && !beforeStart;

  return (
    <div className="exam-layout">
      <GuideDialog open={guide} onClose={closeGuide} config={status.config} folder={status.exam_folder} />
      <ConfirmDialog open={asking} title="¿Terminar el examen?" confirm="Terminar examen" cancel="Seguir con el examen" danger hold onAnswer={answerFinish}>
        <p>Al terminar se quitan las restricciones del ordenador y ya no podrás volver a entrar.</p>
        <ul>
          {paper ? <li>Entrega tu examen en papel al profesor.</li> : <li>Comprueba que has entregado el examen en PoliformaT.</li>}
          <li>Si te falta algo por guardar, hazlo antes.</li>
        </ul>
        <p className="hold-note">Para terminar, mantén pulsado el botón rojo hasta que se llene.</p>
      </ConfirmDialog>
      <Card className="exam-card enter">
        <p className="eyebrow">{paper ? "Examen en papel con apuntes" : "Examen en PoliformaT"}</p>
        <h1>{status.exam_title ?? "Examen"}</h1>
        <p className="exam-time">
          {status.student_name ? `${status.student_name} · ` : ""}
          {formatClock(status.starts_at)} – {formatClock(status.ends_at)}
        </p>

        <div className={`clock${low ? " low" : ""}`} role="timer" aria-live="off">
          <span className="clock-label">{beforeStart ? "Empieza en" : "Tiempo restante"}</span>
          <span className="clock-value">
            {beforeStart && starts ? formatDuration(starts - now) : remaining !== null ? formatDuration(remaining) : "--:--"}
          </span>
          <span className="clock-end">
            {beforeStart ? "Empieza a las" : "Termina a las"}
            <b>{formatClock(beforeStart ? status.starts_at : status.ends_at)}</b>
          </span>
          <span className="clock-bar" aria-hidden="true">
            <i style={{ "--k": elapsed } as CSSProperties} />
          </span>
        </div>

        <div className="chips">
          {status.online ? <Chip tone="ok">Conectado</Chip> : <Chip tone="warn">Sin conexión: se guarda todo y se enviará</Chip>}
          {status.firewall_engaged ? <Chip tone="ok">Red restringida</Chip> : <Chip tone="bad">Red sin restringir</Chip>}
          {status.pending_events > 0 && <Chip tone="neutral">{status.pending_events} por enviar</Chip>}
          <button type="button" className="chip chip-link" onClick={() => setGuide(true)}>
            <Icon name="info" />
            Normas del examen
          </button>
        </div>

        {notice && (
          <p className="notice" role="status">
            {notice}
          </p>
        )}
        <ErrorNote text={error ?? status.last_error} />
      </Card>

      <div className="exam-side">
      {!paper && (
        <Card className="action-card enter-2">
          <h2>
            <span className="icon-tile"><Icon name="globe" /></span>
            Tu examen
          </h2>
          <p className="lead">
            {beforeStart
              ? "Puedes abrir ya el navegador del examen y dejar preparadas tus pestañas: solo cargan las webs permitidas."
              : <>El navegador del examen tiene pestañas y solo abre las webs permitidas. Vuelve aquí con {/Mac/i.test(navigator.platform) ? "⌘ + Tab" : "Alt + Tab"} para ver el tiempo o terminar.</>}
          </p>
          <div className="actions">
            <Button onClick={openBrowser} busy={busy === "browser"} block large icon="globe">
              {beforeStart ? "Preparar el navegador" : "Abrir el navegador del examen"}
            </Button>
            <Button variant="secondary" onClick={prepareSubmission} busy={busy === "receipt"} block icon="file">
              Preparar entrega
            </Button>
          </div>
          <p className="hint">«Preparar entrega» crea un justificante firmado con las huellas de tus archivos. Adjúntalo en PoliformaT junto con tu trabajo.</p>
          <button type="button" className="text-link" onClick={reloadBrowser} disabled={busy === "reload"}>
            ¿PoliformaT se ha quedado en blanco o en negro? Volver a cargarlo
          </button>
        </Card>
      )}

      {paper && (
        <Card className="action-card enter-2">
          <h2>
            <span className="icon-tile"><Icon name="folder" /></span>
            Tus apuntes
          </h2>
          <p className="lead">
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
            <p className="hint" style={{ margin: "14px 0 10px" }}>La carpeta está vacía. Copia ahí los apuntes permitidos antes de empezar.</p>
          )}
          <Button variant="ghost" onClick={refreshInventory} icon="refresh">
            Actualizar lista
          </Button>
        </Card>
      )}

      <div className="footer-actions enter-3">
        <Button variant="ghost" onClick={saveLog} busy={busy === "log"} icon="save">
          Guardar registro
        </Button>
        <Button variant="danger" onClick={finish} busy={busy === "finish"} icon="stop">
          Terminar examen
        </Button>
      </div>
      </div>
    </div>
  );
}