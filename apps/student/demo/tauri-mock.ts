// Modo demo (npm run demo): la interfaz sin el servicio local, con datos de prueba.
// ?view=join|exam|paper|finished|missing elige la pantalla; ?theme=light|dark fija el tema;
// ?update=1 muestra el aviso de versión nueva.
const q = new URLSearchParams(location.search);
const view = q.get("view") ?? "join";
const theme = q.get("theme");
if (theme) localStorage.setItem("testlock-theme", theme);
if (view === "join" && !localStorage.getItem("testlock-name")) localStorage.setItem("testlock-name", "Lucía Pérez García");

const now = Date.now();
const iso = (min: number) => new Date(now + min * 60_000).toISOString();
const paper = view === "paper";

function status() {
  if (view === "missing") throw new Error("No se puede conectar con el servicio local de TestLock.");
  const base = {
    session_id: "demo", student_name: "Lucía Pérez García", config_version: 3, online: true, pending_events: 0, last_error: null,
    firewall: "nftables", firewall_engaged: true, finish_reason: null, config: null,
    exam_title: paper ? "Parcial 2 · Álgebra" : "Parcial 1 · Programación", mode: paper ? "paper" : "poliformat",
    starts_at: iso(-38), ends_at: iso(82), exam_folder: paper ? "C:\\Users\\lucia\\Examen Álgebra" : null,
  };
  if (view === "exam" || view === "paper") return { ...base, state: "active" };
  if (view === "finished") return { ...base, state: "finished", finish_reason: "student", firewall_engaged: false };
  return { ...base, state: "idle", session_id: null };
}

const files = [
  { name: "Apuntes tema 1-4.pdf", path: "a", size: 2_480_000, sha256: null },
  { name: "Formulario.pdf", path: "b", size: 312_000, sha256: null },
  { name: "Ejercicios resueltos.pdf", path: "c", size: 1_120_000, sha256: null },
];

export async function invoke<T>(cmd: string): Promise<T> {
  await new Promise((r) => setTimeout(r, 30));
  switch (cmd) {
    case "agent_status": return status() as T;
    case "agent_inventory": return files as T;
    case "plugin:app|version": return "0.2.0" as T;
    case "latest_version": return null as T;
    case "agent_device": return { fingerprint: "demo", os: "windows", agent_version: "0.1.0", info: {} } as T;
    default: return {} as T;
  }
}