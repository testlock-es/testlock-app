import { useCallback, useEffect, useState } from "react";
import { agent, type AgentStatus, errorText } from "./lib/agent";
import { Join } from "./screens/Join";
import { Exam } from "./screens/Exam";
import { Finished } from "./screens/Finished";
import { AgentMissing } from "./screens/AgentMissing";
import { Logo } from "./screens/ui";
import { ThemeToggle } from "./lib/theme";
import { TitleBar } from "./lib/window";
import { appVersion, findUpdate, type UpdateInfo } from "./lib/update";

type View = "loading" | "agent-missing" | "join" | "exam" | "finished";

const UPDATE_EVERY = 6 * 60 * 60 * 1000;

export default function App() {
  const [status, setStatus] = useState<AgentStatus | null>(null);
  const [agentError, setAgentError] = useState<string | null>(null);
  const [dismissedFinished, setDismissedFinished] = useState(false);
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
  else if (status.state === "finished" && !dismissedFinished) view = "finished";
  else view = "join";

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
        {view === "loading" && <div className="spinner" aria-label="Cargando" />}
        {view === "agent-missing" && <AgentMissing message={agentError ?? ""} onRetry={refresh} />}
        {view === "join" && (
          <Join
            update={update}
            version={version}
            onJoined={(st) => {
              setDismissedFinished(false);
              setStatus(st);
            }}
          />
        )}
        {view === "exam" && status && <Exam status={status} onChange={refresh} />}
        {view === "finished" && status && <Finished status={status} onDone={() => setDismissedFinished(true)} />}
      </main>
    </div>
  );
}
