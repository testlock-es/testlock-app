// Modo demo (npm run demo): la interfaz sin el servicio local, con datos de prueba.
// ?view=join|exam|paper|finished|missing elige la pantalla; ?theme=light|dark fija el tema;
// ?update=1 muestra el aviso de versión nueva.
const q = new URLSearchParams(location.search);
const view = q.get("view") ?? "join";
const theme = q.get("theme");
if (theme) localStorage.setItem("testlock-theme", theme);
if (view === "join" && !localStorage.getItem("testlock-name")) localStorage.setItem("testlock-name", "Lucía Pérez García");

// ?clock=12:41 fija la hora del reloj (para capturas con horas redondas: examen de 12:30 a 14:30).
const clock = q.get("clock")?.match(/^(\d{1,2}):(\d{2})$/);
if (clock) {
  const target = new Date();
  target.setHours(+clock[1], +clock[2], 5, 0);
  const shift = target.getTime() - Date.now();
  const real = Date.now.bind(Date);
  Date.now = () => real() + shift;
}
const now = Date.now();
const iso = (min: number) => new Date(now + min * 60_000).toISOString();
const at = (hm: string) => { const d = new Date(now); const [h, m] = hm.split(":"); d.setHours(+h, +m, 0, 0); return d.toISOString(); };
const paper = view === "paper";

function demoConfig() {
  return {
    exam_id: "demo", version: 3, title: "Parcial", mode: paper ? "paper" : "poliformat",
    starts_at: iso(-38), ends_at: iso(82),
    browser: { kiosk: !paper, start_url: "https://poliformat.upv.es/portal", allow_downloads: paper, allow_clipboard: paper },
    files: { enforce: paper, exam_folder_name: "TestLock Examen" },
    network: {
      allow_ai: false,
      allowed_domains: ["poliformat.upv.es", "*.upv.es", "docs.python.org", "gstatic.com"],
      allowed_ai_domains: paper ? [] : ["gemini.google.com"],
      blocked_domains: [],
    },
    apps: {
      mode: paper ? "denylist" : "allowlist",
      allowed: paper ? [] : ["Visual Studio Code"],
      forbidden: [
        { name: "discord", kind: "teacher", label: null },
        { name: "ChatGPT.exe", kind: "ai", label: "ChatGPT" },
        { name: "AnyDesk.exe", kind: "remote", label: "AnyDesk" },
      ],
      kill_forbidden: true,
    },
  };
}

function status() {
  if (view === "missing") throw new Error("No se puede conectar con el servicio local de TestLock.");
  const base = {
    session_id: "demo", student_name: "Lucía Pérez García", config_version: 3, online: true, pending_events: 0, last_error: null,
    firewall: "nftables", firewall_engaged: true, finish_reason: null, config: demoConfig(),
    exam_title: paper ? "Parcial 2 · Álgebra" : "Parcial 1 · Programación", mode: paper ? "paper" : "poliformat",
    starts_at: clock ? at("12:30") : iso(-38), ends_at: clock ? at("14:30") : iso(82), exam_folder: paper ? "C:\\Users\\lucia\\Examen Álgebra" : null,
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