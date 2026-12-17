// Barra del navegador del examen: pestañas, botones y dirección. Habla solo con TestLock.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import "./browser.css";

interface Tab { id: string; title: string; url: string; loading: boolean }
interface State { tabs: Tab[]; active: string | null; start_url: string | null }

const theme = localStorage.getItem("testlock-theme");
if (theme === "light" || theme === "dark") document.documentElement.dataset.theme = theme;

const tabsEl = document.getElementById("tabs")!;
const address = document.getElementById("address") as HTMLInputElement;
const noticeEl = document.getElementById("notice")!;
let state: State = { tabs: [], active: null, start_url: null };
let noticeTimer: ReturnType<typeof setTimeout> | undefined;

function hostOf(url: string): string {
  try { return new URL(url).host; } catch { return url; }
}

function showNotice(text: string) {
  noticeEl.textContent = text;
  noticeEl.classList.add("on");
  clearTimeout(noticeTimer);
  noticeTimer = setTimeout(() => noticeEl.classList.remove("on"), 5000);
}

function render() {
  tabsEl.replaceChildren();
  for (const t of state.tabs) {
    const tab = document.createElement("div");
    tab.className = "bar-tab" + (t.id === state.active ? " on" : "");
    tab.setAttribute("role", "tab");
    tab.setAttribute("aria-selected", String(t.id === state.active));
    tab.title = `${t.title}\n${t.url}`;
    tab.tabIndex = 0;
    const icon = document.createElement("span");
    icon.className = t.loading ? "bar-spin" : "bar-dot";
    const label = document.createElement("span");
    label.className = "bar-tab-title";
    label.textContent = t.title && t.title !== "Cargando…" ? t.title : hostOf(t.url) || "Cargando…";
    const close = document.createElement("button");
    close.type = "button";
    close.className = "bar-close";
    close.setAttribute("aria-label", `Cerrar ${label.textContent}`);
    close.textContent = "×";
    close.onclick = (e) => { e.stopPropagation(); void invoke("browser_close_tab", { id: t.id }); };
    tab.onclick = () => void invoke("browser_select", { id: t.id });
    tab.onauxclick = (e) => { if (e.button === 1) void invoke("browser_close_tab", { id: t.id }); };
    tab.onkeydown = (e) => { if (e.key === "Enter" || e.key === " ") void invoke("browser_select", { id: t.id }); };
    tab.append(icon, label, close);
    tabsEl.append(tab);
  }
  const add = document.createElement("button");
  add.type = "button";
  add.className = "bar-add";
  add.setAttribute("aria-label", "Nueva pestaña");
  add.title = "Nueva pestaña";
  add.textContent = "+";
  add.onclick = () => void invoke("browser_new_tab", { url: null });
  tabsEl.append(add);

  const active = state.tabs.find((t) => t.id === state.active);
  if (active && document.activeElement !== address) address.value = active.url;
}

document.getElementById("nav")!.addEventListener("submit", (e) => {
  e.preventDefault();
  invoke("browser_go", { input: address.value })
    .then(() => address.blur())
    .catch((err) => showNotice(String(err)));
});
address.addEventListener("focus", () => address.select());
address.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    const active = state.tabs.find((t) => t.id === state.active);
    address.value = active?.url ?? "";
    address.blur();
  }
});
document.querySelectorAll<HTMLButtonElement>("[data-act]").forEach((b) => {
  b.onclick = () => void invoke("browser_action", { action: b.dataset.act }).catch((err) => showNotice(String(err)));
});
window.addEventListener("keydown", (e) => {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "t") { e.preventDefault(); void invoke("browser_new_tab", { url: null }); }
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "w" && state.active) { e.preventDefault(); void invoke("browser_close_tab", { id: state.active }); }
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "l") { e.preventDefault(); address.focus(); }
});

void listen<State>("browser-state", (e) => { state = e.payload; render(); });
void listen<string>("browser-notice", (e) => showNotice(e.payload));
void invoke<State>("browser_state").then((s) => { state = s; render(); });