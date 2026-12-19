import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { agent, type AgentStatus, errorText } from "./lib/agent";
import { Join } from "./screens/Join";
import { Exam } from "./screens/Exam";
import { Finished } from "./screens/Finished";
import { AgentMissing } from "./screens/AgentMissing";
import { Logo } from "./screens/ui";
import { LoadingSkeleton } from "./screens/motion";
import { ThemeToggle } from "./lib/theme";
import { TitleBar } from "./lib/window";
import { appVersion, findUpdate, type UpdateInfo } from "./lib/update";

type View = "loading" | "agent-missing" | "join" | "exam" | "finished";

const UPDATE_EVERY = 6 * 60 * 60 * 1000;

const DISMISSED_KEY = "testlock-finished-dismissed";
/** Identifica el examen terminado (la sesión; si no la hay, el título y la hora de fin). */
function finishedKey(s: AgentStatus): string {
  return s.session_id ?? `${s.exam_title ?? ""}|${s.ends_at ?? ""}`;
}

export default function App() {
  const [status, setStatus] = useState<AgentStatus | null>(null);
  const [agentError, setAgentError] = useState<string | null>(null);
  // Qué examen terminado ya se ha cerrado con «Volver al inicio» (se recuerda al recargar o reabrir la app).
  const [dismissedFinished, setDismissedFinished] = useState<string | null>(() => localStorage.getItem(DISMISSED_KEY));
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const [version, setVersion] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      const st = await agent.status();
      setStatus(st);
      setAgentError(null);
      return st;
    } catch (e) {
      setAgentError(errorText(e));
      return null;
    }
  }, []);

  // Sondeo del agente: rápido durante el examen, lento fuera.
  useEffect(() => {
    refresh();
    const ms = status?.state === "active" ? 2000 : 5000;
    const id = setInterval(refresh, ms);
    return () => clearInterval(id);
  }, [refresh, status?.state]);

  let view: View = "loading";
  if (agentError && !status) view = "agent-missing";
  else if (!status) view = "loading";
  else if (status.state === "active") view = "exam";
  else if (status.state === "finished" && dismissedFinished !== finishedKey(status)) view = "finished";
  else view = "join";

  // La ventana se enseña cuando ya hay algo bonito que ver: la primera pantalla real (o, si el agente
  // tarda, el esqueleto) con las fuentes cargadas. Así no se ve la carga a trozos.
  const shown = useRef(false);
  useEffect(() => {
    if (shown.current) return;
    const reveal = () => {
      if (shown.current) return;
      shown.current = true;
      void document.fonts.ready.then(() => requestAnimationFrame(() => requestAnimationFrame(() => {
        document.documentElement.classList.add("app-shown");
        void invoke("app_ready").catch(() => {});
      })));
    };
    if (view !== "loading") reveal();
    else { const t = setTimeout(reveal, 1200); return () => clearTimeout(t); }
  }, [view]);

  // Actualizaciones: se buscan al abrir la app y cada pocas horas, solo fuera del examen.
  const idle = view === "join";
  useEffect(() => {
    appVersion().then(setVersion);
  }, []);
  useEffect(() => {
    if (!idle) return;
    let alive = true;
    const look = () => findUpdate().then((u) => alive && setUpdate(u));
    look();
    const id = setInterval(look, UPDATE_EVERY);
    return () => {
      alive = false;
      clearInterval(id);
    };
  }, [idle]);

  return (
    <div className="app" data-view={view}>
      <TitleBar>
        <Logo />
        <span className="titlebar-fill" data-tauri-drag-region />
        <ThemeToggle />
      </TitleBar>
      <main className="stage" key={view}>
        {view === "loading" && <LoadingSkeleton />}
        {view === "agent-missing" && <AgentMissing message={agentError ?? ""} onRetry={refresh} />}
        {view === "join" && (
          <Join
            update={update}
            version={version}
            onJoined={(st) => {
              setDismissedFinished(null);
              localStorage.removeItem(DISMISSED_KEY);
              setStatus(st);
            }}
          />
        )}
        {view === "exam" && status && <Exam status={status} onChange={refresh} />}
        {view === "finished" && status && <Finished
            status={status}
            onDone={() => {
              const k = finishedKey(status);
              localStorage.setItem(DISMISSED_KEY, k);
              setDismissedFinished(k);
            }}
          />}
      </main>
    </div>
  );
}
