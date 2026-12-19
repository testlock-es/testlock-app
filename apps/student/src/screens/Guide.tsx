// Instrucciones para el alumno: qué hacer antes, durante y al terminar, y qué permite este examen.
// Sin configuración (pantalla de entrada) explica el funcionamiento general.
import { createPortal } from "react-dom";
import { useEffect, useRef, type ReactNode } from "react";
import type { ExamConfig } from "../lib/agent";
import { Icon } from "./ui";

/** Dominios que el servidor añade para que una web permitida cargue (no los elige el profesor). */
const HELPER_DOMAINS = new Set([
  "poliformat.upv.es", "*.upv.es", "gstatic.com", "accounts.google.com", "apis.google.com", "ogs.google.com",
  "*.clients6.google.com", "fonts.googleapis.com", "googleusercontent.com", "login.microsoftonline.com",
  "aadcdn.msauth.net", "aadcdn.msftauth.net", "res.cdn.office.net", "*.officeapps.live.com",
]);

const KIND_LABEL: Record<string, string> = {
  ai: "asistentes de IA",
  remote: "escritorio remoto y mensajería",
  recorder: "grabación de pantalla",
  vpn: "VPN",
};

function listText(items: string[]): string {
  if (items.length <= 1) return items.join("");
  return `${items.slice(0, -1).join(", ")} y ${items[items.length - 1]}`;
}

function Rule({ ok, children }: { ok: boolean | null; children: ReactNode }) {
  return (
    <li className={`rule ${ok === null ? "rule-info" : ok ? "rule-ok" : "rule-no"}`}>
      <span className="rule-mark" aria-hidden="true">{ok === null ? "i" : ok ? "✓" : "✕"}</span>
      <span>{children}</span>
    </li>
  );
}

const MOD = typeof navigator !== "undefined" && /Mac/i.test(navigator.platform) ? "⌘ + Tab" : "Alt + Tab";

function ExamRules({ cfg, folder }: { cfg: ExamConfig; folder: string | null }) {
  const paper = cfg.mode === "paper";
  const webs = (cfg.network.allowed_domains ?? []).filter((d) => !HELPER_DOMAINS.has(d)).map((d) => d.replace(/^\*\./, ""));
  const aiOk = (cfg.network.allowed_ai_domains ?? []).map((d) => d.replace(/^\*\./, ""));
  const apps = cfg.apps;
  const teacherForbidden = apps?.forbidden.filter((f) => f.kind === "teacher").map((f) => f.label ?? f.name) ?? [];
  const kinds = [...new Set(apps?.forbidden.filter((f) => f.kind !== "teacher").map((f) => KIND_LABEL[f.kind]).filter(Boolean) ?? [])];

  return (
    <ul className="rules">
      {!paper && (
        <Rule ok={true}>
          Haz el examen en el navegador de TestLock (<b>«Abrir el navegador del examen»</b>): tiene pestañas y puedes prepararlo antes de empezar. Para volver aquí y ver el tiempo, usa{" "}
          <kbd>{MOD}</kbd> o la barra de tareas.
        </Rule>
      )}
      <Rule ok={webs.length > 0 ? true : null}>
        {paper ? "Internet está limitado. " : ""}
        Se abren PoliformaT y la web de la UPV{webs.length > 0 ? <>, y además: <b>{listText(webs)}</b></> : ""}. Cualquier otra web no carga, tampoco en tus navegadores.
      </Rule>
      <Rule ok={null}>Si tienes un navegador abierto (Chrome, Edge, Firefox…), al empezar se reinicia y recupera tus pestañas: solo cargarán las webs permitidas.</Rule>
      {cfg.network.allow_ai ? (
        <Rule ok={true}>Puedes usar asistentes de IA.</Rule>
      ) : aiOk.length > 0 ? (
        <Rule ok={true}>
          IA permitida: <b>{listText(aiOk)}</b>. El resto de asistentes de IA está bloqueado.
        </Rule>
      ) : (
        <Rule ok={false}>Los asistentes de IA (ChatGPT, Gemini, Copilot…) están bloqueados.</Rule>
      )}
      {apps?.mode === "allowlist" ? (
        apps.allowed.length > 0 ? (
          <Rule ok={true}>
            Programas que puedes usar: <b>{listText(apps.allowed)}</b>. Las ventanas de cualquier otro se cierran solas, así que guarda lo que tengas abierto antes de empezar.
          </Rule>
        ) : (
          <Rule ok={null}>No necesitas otros programas: las ventanas de los que abras se cierran solas. Guarda lo que tengas abierto antes de empezar.</Rule>
        )
      ) : (
        <Rule ok={true}>Puedes usar tus programas, salvo los prohibidos.</Rule>
      )}
      {(teacherForbidden.length > 0 || kinds.length > 0) && (
        <Rule ok={false}>
          Prohibidos: {teacherForbidden.length > 0 && <b>{listText(teacherForbidden)}</b>}
          {teacherForbidden.length > 0 && kinds.length > 0 ? " y programas de " : kinds.length > 0 ? "programas de " : ""}
          {listText(kinds)}. Si abres uno, TestLock lo cierra al momento.
        </Rule>
      )}
      {cfg.files.enforce && (
        <Rule ok={null}>
          Abre solo archivos de la carpeta <b>{cfg.files.exam_folder_name}</b>
          {folder ? <> (<code>{folder}</code>)</> : null}. Si abres otros, se anota.
        </Rule>
      )}
      {!paper && cfg.browser.allow_clipboard === false && <Rule ok={false}>Copiar y pegar no funciona en la ventana del examen.</Rule>}
      {!paper && (
        <Rule ok={cfg.browser.allow_downloads ? null : false}>
          {cfg.browser.allow_downloads
            ? "Lo que descargues de PoliformaT se guarda en la carpeta del examen."
            : "No se puede descargar nada desde la ventana del examen."}
        </Rule>
      )}
    </ul>
  );
}

export function GuideDialog({
  open,
  onClose,
  config,
  folder = null,
}: {
  open: boolean;
  onClose: () => void;
  config: ExamConfig | null;
  folder?: string | null;
}) {
  const sheetRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    sheetRef.current?.focus();
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);
  if (!open) return null;
  const paper = config?.mode === "paper";

  return createPortal(
    <div className="sheet-backdrop" onClick={onClose}>
      <div ref={sheetRef} tabIndex={-1} className="sheet" role="dialog" aria-modal="true" aria-labelledby="guide-title" onClick={(e) => e.stopPropagation()}>
        <header className="sheet-head">
          <h2 id="guide-title">{config ? "Cómo funciona este examen" : "Cómo funciona TestLock"}</h2>
          <button className="sheet-close" onClick={onClose} aria-label="Cerrar">
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6L6 18" /></svg>
          </button>
        </header>

        <div className="sheet-body">
          <section>
            <h3>Antes de empezar</h3>
            <ol className="steps">
              <li><span>Conecta el cargador y cierra lo que no vayas a usar.</span></li>
              {paper && <li><span>Copia tus apuntes en la carpeta <b>TestLock Examen</b> de tu carpeta personal.</span></li>}
              <li><span>Entra con tu nombre y el código que da tu profesor. TestLock aplica las normas del examen al momento.</span></li>
              <li><span>No cierres TestLock hasta terminar. Si el portátil se reinicia, ábrelo otra vez y entra con el mismo código: sigues donde estabas.</span></li>
            </ol>
          </section>

          <section>
            <h3>Durante el examen</h3>
            {config ? (
              <ExamRules cfg={config} folder={folder} />
            ) : (
              <ul className="rules">
                <Rule ok={null}>Internet queda limitado a lo que permita el examen (normalmente PoliformaT).</Rule>
                <Rule ok={false}>Los asistentes de IA y los programas que prohíba tu profesor no funcionan o se cierran.</Rule>
                <Rule ok={true}>Si se va la conexión, sigue trabajando: todo se guarda y se envía al volver.</Rule>
              </ul>
            )}
          </section>

          <section>
            <h3>Al terminar</h3>
            <ol className="steps">
              <li><span>{paper ? "Entrega el examen como diga tu profesor." : "Entrega el examen en PoliformaT."} Si te pide justificante, pulsa «Preparar entrega».</span></li>
              <li><span>Pulsa <b>«Terminar examen»</b>. La red y tus programas vuelven a la normalidad al momento.</span></li>
            </ol>
          </section>

          <section className="sheet-note">
            <h3>Qué ve tu profesor</h3>
            <p>
              Las webs que abres, los programas que abres y cierras, cuándo sales de la ventana del examen
              {config?.files.enforce ? " y los archivos que abres" : ""}. Nunca la cámara, el micrófono, tu pantalla ni lo que escribes.
            </p>
          </section>
        </div>

        <footer className="sheet-foot">
          <button className="btn btn-primary" onClick={onClose}>
            <span>Entendido</span>
            <Icon name="arrow" />
          </button>
        </footer>
      </div>
    </div>,
    document.body,
  );
}
