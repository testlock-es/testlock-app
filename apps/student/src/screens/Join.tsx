import { useState, type CSSProperties, type FormEvent } from "react";
import { agent, type AgentStatus, errorText } from "../lib/agent";
import { supabase, functionError, SUPABASE_URL, SUPABASE_ANON_KEY } from "../lib/supabase";
import { Button, ErrorNote, Icon } from "./ui";
import type { UpdateInfo } from "../lib/update";
import { GuideDialog } from "./Guide";

interface JoinResponse {
  session_id: string;
  token: string;
  student_name: string;
  last_seq: number;
  last_hash: string;
  server_time: string;
  extra_minutes: number;
  config: { text: string; signature: string; key_id: string; version: number };
}

/** Normaliza lo que teclea el alumno: mayúsculas, sin espacios ni guiones. */
function normalize(code: string) {
  return code.toUpperCase().replace(/[^A-Z0-9]/g, "").slice(0, 8);
}

const NAME_KEY = "testlock-name";

export function Join({ onJoined, update, version }: { onJoined: (st: AgentStatus) => void; update: UpdateInfo | null; version: string | null }) {
  const [name, setName] = useState(() => localStorage.getItem(NAME_KEY) ?? "");
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [step, setStep] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [guide, setGuide] = useState(false);

  async function join(e: FormEvent) {
    e.preventDefault();
    if (code.length < 6) return;
    const cleanName = name.replace(/\s+/g, " ").trim();
    if (cleanName.split(" ").length < 2) {
      setError("Escribe tu nombre y apellidos, como aparecen en PoliformaT.");
      return;
    }
    localStorage.setItem(NAME_KEY, cleanName);
    setBusy(true);
    setError(null);
    try {
      setStep("Identificando este dispositivo…");
      const device = await agent.device();

      setStep("Comprobando el código…");
      const { data, error } = await supabase.functions.invoke<JoinResponse>("join-exam", {
        body: { name: cleanName, code, device: { fingerprint: device.fingerprint, os: device.os, agent_version: device.agent_version, info: device.info } },
      });
      if (error || !data) throw new Error(await functionError(error));

      const skew = Math.abs(Date.parse(data.server_time) - Date.now());
      if (skew > 120_000) {
        throw new Error("La hora de tu ordenador no es correcta. Ajusta la fecha y hora automáticas y vuelve a intentarlo.");
      }

      setStep("Aplicando las restricciones del examen…");
      const st = await agent.start({
        server: { base_url: SUPABASE_URL, anon_key: SUPABASE_ANON_KEY },
        session_id: data.session_id,
        token: data.token,
        student_name: data.student_name,
        last_seq: data.last_seq,
        last_hash: data.last_hash,
        extra_minutes: data.extra_minutes,
        config: data.config,
      });
      onJoined(st);
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
      setStep(null);
    }
  }

  return (
    <div className="join">
      <GuideDialog open={guide} onClose={() => setGuide(false)} config={null} />
      {/* Lado de la marca: el mismo azul de testlock.es y del panel del profesorado */}
      <aside className="join-side">
        <svg className="join-lock" viewBox="92 100 328 340" aria-hidden="true">
          <path d="M140 240a116 116 0 0 1 232 0" />
          <rect x="232" y="216" width="48" height="220" rx="24" />
        </svg>
        <div className="join-pitch enter">
          <h2>Solo lo que permite tu profesor.</h2>
          <ul className="facts">
            <li><Icon name="shield" />Internet se limita a lo que permita el examen.</li>
            <li><Icon name="record" />La actividad queda registrada con fecha y hora.</li>
            <li><Icon name="restore" />Al terminar, tu ordenador vuelve a la normalidad.</li>
          </ul>
          <button type="button" className="side-link" onClick={() => setGuide(true)}>
            ¿Cómo funciona un examen con TestLock?
            <Icon name="arrow" />
          </button>
        </div>
        <p className="join-foot"><span className={`join-version${version ? " on" : ""}`}>TestLock {version ?? "0.0.0"} · </span>testlock.es</p>
      </aside>

      <section className="join-main">
        <div className="join-form enter-2">
          {/* La actualización aparece encima del formulario sin empujarlo (llega unos segundos después). */}
          {update && <div className="update-slot"><UpdateNote update={update} /></div>}
          <p className="eyebrow">Antes de empezar</p>
          <h1>Entra al examen</h1>
          <p className="lead">Escribe tu nombre y el código que te ha dado tu profesor.</p>
          <form className="stack" onSubmit={join}>
            <label className="field">
              <span>Nombre y apellidos</span>
              <input
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="Lucía Pérez García"
                autoComplete="name"
                maxLength={80}
                disabled={busy}
                autoFocus={!name}
              />
            </label>
            <label className="field">
              <span>Código del examen</span>
              <input
                className="code-input"
                value={code}
                onChange={(e) => setCode(normalize(e.target.value))}
                placeholder="ABCD2345"
                autoFocus={!!name}
                autoComplete="off"
                spellCheck={false}
                disabled={busy}
              />
            </label>
            <ErrorNote text={error} />
            <Button type="submit" busy={busy} block large iconAfter="arrow" disabled={code.length < 6 || name.trim().length < 3}>
              {step ?? "Entrar al examen"}
            </Button>
          </form>
          {/* SOLO PARA PRUEBAS: quitar este botón antes de la versión definitiva. */}
          <button type="button" className="test-browser" onClick={() => agent.openTestBrowser().catch((e) => setError(String(e)))}>
            <span className="test-badge">Pruebas</span>
            Abrir el navegador del examen sin examen
          </button>
        </div>
      </section>
    </div>
  );
}

/** Aviso de versión nueva. En Windows y macOS se instala desde aquí; en Linux, desde la web. */
function UpdateNote({ update }: { update: UpdateInfo }) {
  const [progress, setProgress] = useState<number | null | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);
  const [guide, setGuide] = useState(false);
  const installing = progress !== undefined;

  async function install() {
    if (!update.install) return;
    setError(null);
    setProgress(null);
    try {
      await update.install(setProgress);
    } catch (e) {
      setProgress(undefined);
      setError(`No se ha podido actualizar: ${errorText(e)}`);
    }
  }

  // Sin recuadro ni textos de más: un botón que, al pulsarlo, se estira y se convierte en la barra de
  // descarga, con el mismo ancho que los campos de abajo.
  if (!update.install) {
    return (
      <a className="update-cta enter" href="https://testlock.es/descargar" target="_blank" rel="noreferrer">
        <Icon name="save" />Versión {update.version} disponible en testlock.es
      </a>
    );
  }
  const pct = progress == null ? null : Math.round(progress * 100);
  return (
    <div className={`update-cta enter${installing ? " is-progress" : ""}`} role="status" aria-live="polite" style={{ "--k": progress ?? 0 } as CSSProperties}>
      <button type="button" className="uc-btn" onClick={installing ? undefined : install} aria-disabled={installing || undefined}>
        <span className="uc-label"><Icon name="save" />Actualizar a la versión {update.version}</span>
        <span className="uc-track" aria-hidden="true"><i className={progress === null ? "busy" : ""} /></span>
      </button>
      <span className="uc-note">
        {error ?? (installing ? (pct === null ? "Preparando…" : pct >= 100 ? "Instalando… la app se abrirá sola" : `Descargando · ${pct} %`) : "")}
      </span>
    </div>
  );
}