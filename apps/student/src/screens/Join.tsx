import { useState, type FormEvent } from "react";
import { agent, type AgentStatus, errorText } from "../lib/agent";
import { supabase, functionError, SUPABASE_URL, SUPABASE_ANON_KEY } from "../lib/supabase";
import { Button, Card, ErrorNote, Icon } from "./ui";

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

export function Join({ onJoined }: { onJoined: (st: AgentStatus) => void }) {
  const [name, setName] = useState(() => localStorage.getItem(NAME_KEY) ?? "");
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [step, setStep] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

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
    <div className="screen">
      <header className="join-head enter">
        <p className="eyebrow">Antes de empezar</p>
        <h1>Entra al examen</h1>
        <p className="lead">Escribe tu nombre y el código que te ha dado tu profesor.</p>
      </header>
      <Card className="join-card enter-2">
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
      </Card>
      <ul className="facts enter-3">
        <li><Icon name="shield" />Internet se limita a lo que permita el examen.</li>
        <li><Icon name="record" />La actividad queda registrada con fecha y hora.</li>
        <li><Icon name="restore" />Al terminar, tu ordenador vuelve a la normalidad.</li>
      </ul>
    </div>
  );
}