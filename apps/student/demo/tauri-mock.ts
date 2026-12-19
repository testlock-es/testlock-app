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

// Navegador del examen (/browser.html): pestañas simuladas, sin vistas web reales.
const allowedHosts = ["poliformat.upv.es", "upv.es", "docs.python.org", "gemini.google.com", "developer.mozilla.org", "es.wikipedia.org", "cplusplus.com", "numpy.org", "pandas.pydata.org", "matplotlib.org", "stackoverflow.com", "w3schools.com", "geeksforgeeks.org", "learn.microsoft.com"];
const br = {
  next: 1,
  closed: [] as string[],
  tabs: [{ id: "tab-1", title: "PoliformaT", url: "https://poliformat.upv.es/portal", loading: false, blank: false, shown: true }],
  active: "tab-1" as string | null,
};
function browserState() {
  return {
    tabs: br.tabs, active: br.active, start_url: "https://poliformat.upv.es/portal", title: "Parcial 1 · Programación",
    shortcuts: allowedHosts.map((h) => ({ url: h === "poliformat.upv.es" ? "https://poliformat.upv.es/portal" : `https://${h}/`, host: h })),
    search: [{ name: "Wikipedia", url: "https://es.wikipedia.org/w/index.php?search={q}" }, { name: "Documentación de Python", url: "https://docs.python.org/3/search.html?q={q}" }],
    history: [{ title: "Built-in Functions — Python 3.13", url: "https://docs.python.org/3/library/functions.html" }],
  };
}
async function pushBrowser() {
  const { emit } = await import("./event-mock");
  emit("browser-state", browserState());
}
function titleFor(url: string) {
  try { return new URL(url).host.replace(/^www\./, ""); } catch { return url; }
}
function openTab(url?: string | null) {
  const id = `tab-${++br.next}`;
  const at = br.tabs.findIndex((t) => t.id === br.active) + 1 || br.tabs.length;
  br.tabs.splice(at, 0, { id, title: url ? "Cargando…" : "Nueva pestaña", url: url ?? "", loading: !!url, blank: !url, shown: false });
  br.active = id;
  if (url) setTimeout(() => { const t = br.tabs.find((x) => x.id === id); if (t) { t.loading = false; t.title = titleFor(url); pushBrowser(); revealSoon(id); } }, 900);
}
// Como TestLock: la primera página ya está pintada → la barra cierra «Abriendo…» y pide enseñarla.
async function revealSoon(id: string) {
  const { emit } = await import("./event-mock");
  emit("browser-reveal", id);
}
function browserCmd(cmd: string, args: Record<string, unknown>) {
  switch (cmd) {
    case "browser_reveal": { const t = br.tabs.find((x) => x.id === args.id); if (t) t.shown = true; break; }
    case "browser_background": return null;
    case "browser_state": return browserState();
    case "browser_new_tab": openTab(args.url as string | undefined); break;
    case "browser_select": br.active = args.id as string; break;
    case "browser_close_tab": {
      const i = br.tabs.findIndex((t) => t.id === args.id);
      if (i < 0) break;
      const [gone] = br.tabs.splice(i, 1);
      if (gone.url) br.closed.push(gone.url);
      if (br.active === gone.id) br.active = br.tabs[Math.min(i, br.tabs.length - 1)]?.id ?? null;
      if (!br.tabs.length) openTab(null);
      break;
    }
    case "browser_go": {
      const t = br.tabs.find((x) => x.id === br.active);
      let u = String(args.input);
      if (!/^https?:/.test(u)) u = `https://${u}`;
      if (t) { const first = t.blank; t.url = u; t.blank = false; if (first) t.shown = false; t.loading = true; t.title = "Cargando…"; setTimeout(() => { t.loading = false; t.title = titleFor(u); pushBrowser(); if (first) revealSoon(t.id); }, 900); }
      break;
    }
    default: return {};
  }
  pushBrowser();
  return null;
}
// Atajos de teclado como los atiende TestLock (en la app real llegan desde WebView2).
if (location.pathname.endsWith("browser.html")) {
  window.addEventListener("keydown", async (e) => {
    if (!e.ctrlKey) return;
    const k = e.key.toLowerCase();
    const ids = br.tabs.map((t) => t.id);
    const pos = Math.max(0, ids.indexOf(br.active ?? ""));
    if (k === "t" && e.shiftKey) { const u = br.closed.pop(); if (u) openTab(u); }
    else if (k === "t") openTab(null);
    else if (k === "w") { e.preventDefault(); browserCmd("browser_close_tab", { id: br.active }); return; }
    else if (k === "tab") br.active = ids[(pos + (e.shiftKey ? ids.length - 1 : 1)) % ids.length];
    else if (/^[1-8]$/.test(k)) br.active = ids[+k - 1] ?? br.active;
    else if (k === "9") br.active = ids[ids.length - 1];
    else if (k === "l") { e.preventDefault(); (await import("./event-mock")).emit("browser-focus-address"); return; }
    else return;
    e.preventDefault();
    pushBrowser();
  });
}

export async function invoke<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  await new Promise((r) => setTimeout(r, 30));
  if (cmd.startsWith("browser_")) return browserCmd(cmd, args) as T;
  // ?slow=1: el servicio tarda en contestar (para ver los esqueletos de carga).
  if (cmd === "agent_status" && q.has("slow") && performance.now() < 9000) await new Promise((r) => setTimeout(r, 9000 - performance.now()));
  switch (cmd) {
    case "agent_status": return status() as T;
    case "agent_inventory": return files as T;
    case "plugin:app|version": return "0.2.0" as T;
    case "latest_version": return null as T;
    case "open_test_browser": window.open("/browser.html", "_blank"); return null as T;
    case "agent_device": return { fingerprint: "demo", os: "windows", agent_version: "0.1.0", info: {} } as T;
    default: return {} as T;
  }
}