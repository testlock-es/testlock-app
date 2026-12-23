// Barra del navegador del examen: pestañas, botones, dirección y la página de inicio de las pestañas
// nuevas (accesos a las webs permitidas y buscador). Habla solo con TestLock.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import "./browser.css";
import { paintTheme } from "./lib/wave";

interface Tab { id: string; title: string; url: string; loading: boolean; blank: boolean; shown: boolean }
interface Shortcut { url: string; host: string }
interface SearchSite { name: string; url: string }
interface Visit { title: string; url: string }
interface State {
  tabs: Tab[];
  active: string | null;
  start_url: string | null;
  title: string;
  shortcuts: Shortcut[];
  search: SearchSite[];
  history: Visit[];
}

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;

// Botones propios de la ventana (no lleva la barra del sistema). En macOS, a la izquierda.
function win() {
  try { return getCurrentWindow(); } catch { return null; }
}
if (/Mac/.test(navigator.userAgent)) document.body.classList.add("mac");
document.getElementById("win")?.addEventListener("click", (e) => {
  const b = (e.target as HTMLElement).closest<HTMLButtonElement>("[data-win]");
  const w = win();
  if (!b || !w) return;
  if (b.dataset.win === "min") void w.minimize();
  else if (b.dataset.win === "max") void w.toggleMaximize();
  else void w.close();
});
{
  const w = win();
  const maxBtn = document.querySelector<HTMLButtonElement>('[data-win="max"]');
  const sync = () => w?.isMaximized().then((m) => {
    if (!maxBtn) return;
    maxBtn.setAttribute("aria-label", m ? "Restaurar" : "Maximizar");
    maxBtn.querySelector("svg")!.innerHTML = m ? '<path d="M4.5 2.5h5v5M2.5 4.5h5v5h-5z" />' : '<rect x="2.5" y="2.5" width="7" height="7" rx="1.2" />';
  }).catch(() => {});
  sync();
  w?.onResized(sync).catch(() => {});
}
const tabsEl = $("tabs");
const ind = $("ind");
const addBtn = $<HTMLButtonElement>("add");
const address = $<HTMLInputElement>("address");
const noticeEl = $("notice");
const progress = $("progress");
const home = $("home");
const q = $<HTMLInputElement>("q");
const results = $("results");
const opening = $("opening");

const reduced = matchMedia("(prefers-reduced-motion: reduce)");
const MAX_SITES = 12;

let state: State = { tabs: [], active: null, start_url: null, title: "", shortcuts: [], search: [], history: [] };
let noticeTimer: ReturnType<typeof setTimeout> | undefined;
let pendingQuery: string | null = null;
let lastActive: string | null = null;
let lastHomeTab: string | null = null;

// ---------------------------------------------------------------------------------------------
// Tema (el mismo que la ventana de TestLock, también si cambia mientras está abierto)
// ---------------------------------------------------------------------------------------------
function setThemeAttr() {
  const t = localStorage.getItem("testlock-theme");
  if (t === "light" || t === "dark") document.documentElement.dataset.theme = t;
  else delete document.documentElement.dataset.theme;
}
/** Cambio de tema desde la ventana de TestLock: con la misma onda, desde la esquina de arriba a la
 *  derecha (donde está el selector de tema en TestLock). */
function themeChanged() {
  const before = getComputedStyle(document.documentElement).getPropertyValue("--home-bg").trim();
  const probe = document.documentElement.dataset.theme;
  setThemeAttr();
  const after = getComputedStyle(document.documentElement).getPropertyValue("--home-bg").trim();
  if (before === after) { applyTheme(); return; }
  // Vuelve al tema anterior un instante para que la captura «vieja» sea la de antes.
  if (probe) document.documentElement.dataset.theme = probe; else delete document.documentElement.dataset.theme;
  paintTheme({ x: innerWidth - 60, y: 20 }, applyTheme, after);
}
function applyTheme() {
  setThemeAttr();
  // TestLock pinta la barra de este color mientras crece: así no asoma blanco al abrir el inicio.
  const bg = getComputedStyle(document.documentElement).getPropertyValue("--home-bg").trim();
  if (/^#[0-9a-f]{6}$/i.test(bg)) void invoke("browser_background", { color: bg }).catch(() => {});
}
applyTheme();
window.addEventListener("storage", (e) => { if (e.key === "testlock-theme") themeChanged(); });
matchMedia("(prefers-color-scheme: dark)").addEventListener("change", themeChanged);

// ---------------------------------------------------------------------------------------------
// Nombres e iconos de las webs
// ---------------------------------------------------------------------------------------------
const NAMES: Record<string, string> = {
  "poliformat.upv.es": "PoliformaT", "upv.es": "UPV", "intranet.upv.es": "Intranet UPV", "riunet.upv.es": "RiuNet",
  "wikipedia.org": "Wikipedia", "docs.python.org": "Documentación de Python", "developer.mozilla.org": "MDN Web Docs",
  "google.com": "Google", "bing.com": "Bing", "duckduckgo.com": "DuckDuckGo", "chatgpt.com": "ChatGPT",
  "gemini.google.com": "Gemini", "claude.ai": "Claude", "copilot.microsoft.com": "Copilot", "github.com": "GitHub",
  "stackoverflow.com": "Stack Overflow", "geogebra.org": "GeoGebra", "desmos.com": "Desmos",
  "wolframalpha.com": "Wolfram|Alpha", "rae.es": "RAE", "dle.rae.es": "Diccionario de la RAE",
  "wordreference.com": "WordReference", "learn.microsoft.com": "Microsoft Learn", "cppreference.com": "cppreference",
  "w3schools.com": "W3Schools", "youtube.com": "YouTube", "deepl.com": "DeepL", "overleaf.com": "Overleaf",
  "office.com": "Microsoft 365", "drive.google.com": "Google Drive", "docs.google.com": "Google Docs",
};

function bareHost(host: string) { return host.replace(/^www\./, "").toLowerCase(); }

function siteName(host: string): string {
  const h = bareHost(host);
  if (NAMES[h]) return NAMES[h];
  const parts = h.split(".");
  for (let i = 1; i < parts.length - 1; i++) {
    const parent = parts.slice(i).join(".");
    if (!NAMES[parent]) continue;
    // es.wikipedia.org → Wikipedia; aulavirtual.upv.es → Aulavirtual · UPV
    return i === 1 && !["es", "en", "m", "www"].includes(parts[0]) ? `${cap(parts[0])} · ${NAMES[parent]}` : NAMES[parent];
  }
  const main = parts.length >= 3 ? parts[parts.length - 3] : parts[0];
  return cap(main);
}
function cap(s: string) { return s ? s[0].toUpperCase() + s.slice(1) : s; }

function hostOf(url: string): string {
  try { return new URL(url).host; } catch { return ""; }
}

/** Icono de la web: su favicon; si no carga, la inicial en un cuadrado de color. */
function siteIcon(host: string, size: "sm" | "lg"): HTMLElement {
  const box = document.createElement("span");
  box.className = `fav fav-${size}`;
  const name = siteName(host);
  box.dataset.letter = name.replace(/[^\p{L}\p{N}]/gu, "").slice(0, 1).toUpperCase() || "·";
  box.style.setProperty("--hue", String(hue(bareHost(host))));
  if (host) {
    const img = document.createElement("img");
    img.alt = "";
    img.decoding = "async";
    img.referrerPolicy = "no-referrer";
    img.src = `https://${host}/favicon.ico`;
    img.onload = () => { if (img.naturalWidth > 1) box.classList.add("has-img"); };
    img.onerror = () => img.remove();
    box.append(img);
  }
  return box;
}
function hue(s: string) { let h = 0; for (const c of s) h = (h * 31 + c.charCodeAt(0)) % 360; return h; }

// ---------------------------------------------------------------------------------------------
// Avisos
// ---------------------------------------------------------------------------------------------
function showNotice(text: string) {
  noticeEl.textContent = text;
  noticeEl.classList.add("on");
  clearTimeout(noticeTimer);
  noticeTimer = setTimeout(() => noticeEl.classList.remove("on"), 5000);
}

// ---------------------------------------------------------------------------------------------
// Pestañas: cada una conserva su elemento para poder animar su entrada y su salida, y el fondo de
// la activa se desliza de una a otra (el borde de delante va primero y el de detrás lo alcanza).
// ---------------------------------------------------------------------------------------------
const tabEls = new Map<string, HTMLElement>();
let tracking = 0;

function tabLabel(t: Tab) {
  if (t.blank) return "Nueva pestaña";
  if (t.title && t.title !== "Cargando…") return t.title;
  return bareHost(hostOf(t.url)) || "Cargando…";
}

function makeTab(t: Tab): HTMLElement {
  const el = document.createElement("div");
  el.className = "bar-tab";
  el.setAttribute("role", "tab");
  el.tabIndex = 0;
  el.dataset.id = t.id;
  const icon = document.createElement("span");
  icon.className = "bar-tab-icon";
  const label = document.createElement("span");
  label.className = "bar-tab-title";
  const close = document.createElement("button");
  close.type = "button";
  close.className = "bar-close";
  close.innerHTML = '<svg viewBox="0 0 24 24"><path d="M7 7l10 10M17 7L7 17"/></svg>';
  close.title = "Cerrar pestaña (Ctrl+W)";
  close.onclick = (e) => { e.stopPropagation(); void invoke("browser_close_tab", { id: t.id }); };
  el.onpointerdown = (e) => { if (e.button === 0 && !(e.target as HTMLElement).closest(".bar-close")) void invoke("browser_select", { id: t.id }); };
  el.onauxclick = (e) => { if (e.button === 1) { e.preventDefault(); void invoke("browser_close_tab", { id: t.id }); } };
  el.onkeydown = (e) => { if (e.key === "Enter" || e.key === " ") void invoke("browser_select", { id: t.id }); };
  el.append(icon, label, close);
  return el;
}

function updateTab(el: HTMLElement, t: Tab, on: boolean) {
  el.classList.toggle("on", on);
  el.setAttribute("aria-selected", String(on));
  const name = tabLabel(t);
  el.title = t.blank ? name : `${name}\n${t.url}`;
  (el.querySelector(".bar-tab-title") as HTMLElement).textContent = name;
  (el.querySelector(".bar-close") as HTMLElement).setAttribute("aria-label", `Cerrar ${name}`);
  const icon = el.querySelector(".bar-tab-icon") as HTMLElement;
  const host = t.blank ? "" : hostOf(t.url);
  if (icon.dataset.host !== host || !icon.firstChild) {
    icon.dataset.host = host;
    icon.replaceChildren(t.blank ? newTabGlyph() : siteIcon(host, "sm"));
  }
  icon.classList.toggle("loading", t.loading);
}

function newTabGlyph() {
  const s = document.createElement("span");
  s.className = "fav fav-sm fav-new";
  s.innerHTML = '<svg viewBox="0 0 24 24"><circle cx="11" cy="11" r="6.5"/><path d="M20 20l-4-4"/></svg>';
  return s;
}

// Anchos de las pestañas: todas miden lo mismo (entre 96 y 220 px) y el cambio se anima con una
// transición de su base flexible (variable --tw en la tira). Al cerrar una pestaña con el ratón
// sobre la tira, el ancho no cambia (como en Chrome): la cerrada se pliega, las de su izquierda no se
// mueven y las de su derecha ocupan su hueco. Al salir el ratón, todas se ajustan con suavidad.
const TAB_MIN = 96;
const TAB_MAX = 220;
const TAB_MS = 300;
let frozen = false;
let thawTimer: ReturnType<typeof setTimeout> | undefined;

function fitTabs() {
  const live = [...tabEls.values()].filter((t) => !t.classList.contains("leaving")).length;
  if (!live) return;
  const cs = getComputedStyle(tabsEl);
  const avail = tabsEl.clientWidth - parseFloat(cs.paddingLeft) - parseFloat(cs.paddingRight) - addBtn.offsetWidth - 8 - 2 * live;
  const w = Math.max(TAB_MIN, Math.min(TAB_MAX, Math.floor(avail / live)));
  if (tabsEl.style.getPropertyValue("--tw") !== `${w}px`) {
    tabsEl.style.setProperty("--tw", `${w}px`);
    track(TAB_MS + 40);
  }
}

function thawWidths() {
  if (!frozen) return;
  frozen = false;
  fitTabs();
}
tabsEl.addEventListener("pointerleave", () => { clearTimeout(thawTimer); thawTimer = setTimeout(thawWidths, 300); });
tabsEl.addEventListener("pointerenter", () => clearTimeout(thawTimer));
// Al cambiar el tamaño de la ventana, sin animación (seguiría al borde con retraso).
let resizeTimer: ReturnType<typeof setTimeout> | undefined;
// (Solo cuando cambia el ancho: al abrir el inicio, la barra crece en alto y eso no debe cortar la
// animación de la pestaña nueva.)
let lastW = innerWidth;
window.addEventListener("resize", () => {
  if (innerWidth === lastW) return;
  lastW = innerWidth;
  tabsEl.classList.add("no-anim");
  if (!frozen) fitTabs();
  clearTimeout(resizeTimer);
  resizeTimer = setTimeout(() => tabsEl.classList.remove("no-anim"), 120);
});

function animateIn(el: HTMLElement) {
  if (reduced.matches) return;
  // Entra desde ancho cero y transparente; la transición CSS la lleva a su ancho.
  el.classList.add("entering");
  void el.offsetWidth;
  requestAnimationFrame(() => el.classList.remove("entering"));
  track(TAB_MS + 40);
}

function animateOut(el: HTMLElement) {
  el.classList.add("leaving");
  el.removeAttribute("role");
  if (reduced.matches) { el.remove(); return; }
  // Con el ratón encima, el resto conserva su ancho; si no (Ctrl+W), se reajustan a la vez.
  if (tabsEl.matches(":hover")) { frozen = true; clearTimeout(thawTimer); }
  else fitTabs();
  let done = false;
  const end = () => { if (!done) { done = true; el.remove(); } };
  el.addEventListener("transitionend", (e) => { if (e.target === el && e.propertyName === "flex-basis") end(); });
  setTimeout(end, TAB_MS + 120);
  track(TAB_MS + 40);
}

/** Mientras las pestañas cambian de ancho, el fondo de la activa las sigue sin retraso. */
function track(ms: number) {
  const until = performance.now() + ms;
  tracking = Math.max(tracking, until);
  ind.classList.add("track");
  const step = () => {
    placeIndicator(false);
    if (performance.now() < tracking) requestAnimationFrame(step);
    else ind.classList.remove("track");
  };
  requestAnimationFrame(step);
}

let indLeft = -1;
function placeIndicator(glide: boolean) {
  const el = state.active ? tabEls.get(state.active) : undefined;
  if (!el) { ind.style.opacity = "0"; return; }
  const left = el.offsetLeft;
  const right = tabsEl.scrollWidth - (el.offsetLeft + el.offsetWidth);
  if (glide && !reduced.matches && indLeft >= 0) {
    // Hacia la derecha se adelanta el borde derecho; hacia la izquierda, el izquierdo.
    const toRight = left > indLeft;
    ind.style.transitionDuration = toRight ? "300ms, 170ms" : "170ms, 300ms";
  }
  ind.style.left = `${left}px`;
  ind.style.right = `${right}px`;
  ind.style.opacity = "1";
  indLeft = left;
}

/** Desplaza la tira solo en horizontal para que se vea la pestaña (scrollIntoView también la movía
 *  en vertical unos píxeles, y los nombres de todas daban un pequeño bote). */
function revealTab(el: HTMLElement | undefined) {
  if (!el) return;
  tabsEl.scrollTop = 0;
  const l = el.offsetLeft, r = l + el.offsetWidth;
  if (l < tabsEl.scrollLeft) tabsEl.scrollTo({ left: l - 8, behavior: reduced.matches ? "auto" : "smooth" });
  else if (r > tabsEl.scrollLeft + tabsEl.clientWidth) tabsEl.scrollTo({ left: r - tabsEl.clientWidth + 40, behavior: reduced.matches ? "auto" : "smooth" });
}

function renderTabs() {
  const seen = new Set<string>();
  // Cada pestaña se coloca tras la anterior sin tocar las que se están cerrando: así ninguna salta
  // de sitio mientras otra se pliega.
  let prev: Element = ind;
  const nextLive = (from: Element) => {
    let n = from.nextElementSibling;
    while (n && n.classList.contains("leaving")) n = n.nextElementSibling;
    return n;
  };
  // Las que se van se marcan antes de colocar el resto, para que nadie se cuele delante de ellas.
  const live = new Set(state.tabs.map((t) => t.id));
  for (const [id, el] of tabEls) {
    if (!live.has(id)) { tabEls.delete(id); animateOut(el); }
  }
  const adding = state.tabs.some((t) => !tabEls.has(t.id));
  for (const t of state.tabs) {
    seen.add(t.id);
    let el = tabEls.get(t.id);
    const isNew = !el;
    if (!el) { el = makeTab(t); tabEls.set(t.id, el); }
    updateTab(el, t, t.id === state.active);
    const at = nextLive(prev);
    if (at !== el) tabsEl.insertBefore(el, at ?? addBtn);
    prev = el;
    if (isNew && lastActive !== null) animateIn(el);
  }
  // Una pestaña nueva siempre reajusta el ancho (aunque estuviera fijo tras cerrar otra).
  if (adding) { frozen = false; fitTabs(); }
  else if (!frozen) fitTabs();
  const changed = lastActive !== state.active;
  if (performance.now() >= tracking) placeIndicator(changed);
  if (changed) revealTab(tabEls.get(state.active ?? ""));
  lastActive = state.active;
}

// ---------------------------------------------------------------------------------------------
// Página de inicio de las pestañas nuevas
// ---------------------------------------------------------------------------------------------
interface Result { kind: "go" | "site" | "visit" | "search"; title: string; sub: string; url: string; host: string }
let items: Result[] = [];
let sel = 0;

function norm(s: string) { return s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase(); }

function looksLikeUrl(s: string) {
  const v = s.trim();
  return !!v && !/\s/.test(v) && (/^[a-z]+:\/\//i.test(v) || /^[^.]+(\.[^.]+)+(\/.*)?$/.test(v));
}

function toUrl(s: string) { return /^[a-z]+:\/\//i.test(s.trim()) ? s.trim() : `https://${s.trim()}`; }

function score(hay: string, needle: string) {
  const h = norm(hay);
  if (h.startsWith(needle)) return 3;
  if (h.split(/[\s./·|-]+/).some((w) => w.startsWith(needle))) return 2;
  return h.includes(needle) ? 1 : 0;
}

function buildResults(raw: string): Result[] {
  const query = raw.trim();
  const n = norm(query);
  if (!n) return [];
  const out: Result[] = [];
  if (looksLikeUrl(query)) {
    const host = hostOf(toUrl(query));
    out.push({ kind: "go", title: `Ir a ${query}`, sub: "Dirección web", url: toUrl(query), host });
  }
  const sites = state.shortcuts
    .map((s) => ({ s, k: Math.max(score(siteName(s.host), n), score(s.host, n)) }))
    .filter((x) => x.k > 0)
    .sort((a, b) => b.k - a.k)
    .slice(0, 6)
    .map(({ s }) => ({ kind: "site" as const, title: siteName(s.host), sub: bareHost(s.host), url: s.url, host: s.host }));
  out.push(...sites);
  const visits = state.history
    .map((v) => ({ v, k: Math.max(score(v.title, n), score(v.url, n)) }))
    .filter((x) => x.k > 0)
    .sort((a, b) => b.k - a.k)
    .slice(0, 6)
    .map(({ v }) => ({ kind: "visit" as const, title: v.title || bareHost(hostOf(v.url)), sub: v.url.replace(/^https?:\/\//, ""), url: v.url, host: hostOf(v.url) }));
  out.push(...visits);
  if (!looksLikeUrl(query)) {
    for (const s of state.search.slice(0, 4)) {
      out.push({ kind: "search", title: `Buscar «${query}» en ${s.name}`, sub: bareHost(hostOf(s.url)), url: s.url.replace("{q}", encodeURIComponent(query)), host: hostOf(s.url) });
    }
  }
  return out;
}

const KIND_LABEL: Record<Result["kind"], string> = { go: "Abrir", site: "Web permitida", visit: "Visitada", search: "Buscar" };

function renderResults() {
  items = buildResults(q.value);
  sel = Math.min(sel, Math.max(items.length - 1, 0));
  const has = q.value.trim().length > 0;
  home.classList.toggle("has-query", has);
  q.setAttribute("aria-expanded", String(has));
  $("recent-block").hidden = state.history.length === 0;
  // Al borrar, la lista se queda como estaba mientras se desvanece.
  if (!has) return;
  results.replaceChildren();
  if (!items.length) {
    const li = document.createElement("li");
    li.className = "home-empty";
    li.textContent = "Ninguna web permitida coincide. Prueba con otro nombre o pide al profesor la dirección.";
    results.append(li);
    return;
  }
  items.forEach((it, i) => {
    const li = document.createElement("li");
    li.className = "home-result" + (i === sel ? " on" : "");
    li.id = `r-${i}`;
    li.setAttribute("role", "option");
    li.setAttribute("aria-selected", String(i === sel));
    li.style.setProperty("--i", String(i));
    const text = document.createElement("span");
    text.className = "home-result-text";
    const t = document.createElement("b");
    t.textContent = it.title;
    const s = document.createElement("small");
    s.textContent = it.sub;
    text.append(t, s);
    const tag = document.createElement("span");
    tag.className = "home-result-tag";
    tag.textContent = KIND_LABEL[it.kind];
    li.append(siteIcon(it.host, "sm"), text, tag);
    li.onpointermove = () => { if (sel !== i) { sel = i; markSel(); } };
    li.onmousedown = (e) => e.preventDefault();
    li.onclick = (e) => openUrl(it.url, e.ctrlKey || e.metaKey);
    li.onauxclick = (e) => { if (e.button === 1) openUrl(it.url, true); };
    results.append(li);
  });
  q.setAttribute("aria-activedescendant", `r-${sel}`);
}

function markSel() {
  results.querySelectorAll<HTMLElement>(".home-result").forEach((li, i) => {
    li.classList.toggle("on", i === sel);
    li.setAttribute("aria-selected", String(i === sel));
    if (i === sel) li.scrollIntoView({ block: "nearest" });
  });
  q.setAttribute("aria-activedescendant", `r-${sel}`);
}

function renderSites() {
  const grid = $("sites");
  grid.replaceChildren();
  state.shortcuts.slice(0, MAX_SITES).forEach((s, i) => {
    const a = document.createElement("a");
    a.className = "home-site";
    a.href = s.url;
    a.style.setProperty("--i", String(i));
    const name = document.createElement("b");
    name.textContent = siteName(s.host);
    const host = document.createElement("small");
    host.textContent = i === 0 ? "Página del examen" : bareHost(s.host);
    a.append(siteIcon(s.host, "lg"), name, host);
    if (i === 0) a.classList.add("exam");
    a.onclick = (e) => {
      e.preventDefault();
      const newTab = e.ctrlKey || e.metaKey;
      if (!newTab) a.classList.add("is-opening");
      openUrl(s.url, newTab);
    };
    a.onauxclick = (e) => { if (e.button === 1) { e.preventDefault(); openUrl(s.url, true); } };
    grid.append(a);
  });
  const extra = state.shortcuts.length - MAX_SITES;
  const more = $("more");
  more.hidden = extra <= 0;
  more.textContent = extra > 0 ? `Y ${extra} más: escribe su nombre en el buscador para encontrarlas.` : "";

  const recent = $("recent");
  recent.replaceChildren();
  for (const v of state.history.slice(0, 5)) {
    const li = document.createElement("li");
    const a = document.createElement("a");
    a.href = v.url;
    const t = document.createElement("b");
    t.textContent = v.title || bareHost(hostOf(v.url));
    const u = document.createElement("small");
    u.textContent = v.url.replace(/^https?:\/\//, "");
    a.append(siteIcon(hostOf(v.url), "sm"), t, u);
    a.onclick = (e) => { e.preventDefault(); openUrl(v.url, e.ctrlKey || e.metaKey); };
    li.append(a);
    recent.append(li);
  }
}

function openUrl(url: string, newTab = false) {
  const p = newTab ? invoke("browser_new_tab", { url }) : invoke("browser_go", { input: url });
  p.catch((err) => showNotice(String(err)));
}

// «Abriendo…» de la pestaña cuya primera página se está dibujando fuera de la vista.
let openingFor = "";
function renderOpening(active: Tab | undefined) {
  const on = !!active && !active.blank && !active.shown;
  opening.classList.toggle("on", on);
  opening.setAttribute("aria-hidden", String(!on));
  if (!on) { openingFor = ""; return; }
  const host = hostOf(active!.url);
  const key = `${active!.id}|${host}`;
  if (openingFor === key) return;
  openingFor = key;
  opening.classList.remove("done");
  $("opening-icon").replaceChildren(siteIcon(host, "lg"));
  $("opening-name").textContent = `Abriendo ${siteName(host) || "la web"}`;
  $("opening-host").textContent = bareHost(host);
}

function renderHome(active: Tab | undefined) {
  const on = !!active?.blank;
  document.body.classList.toggle("is-home", on);
  home.classList.toggle("on", on);
  home.setAttribute("aria-hidden", String(!on));
  renderOpening(active);
  if (!on) { lastHomeTab = null; return; }
  $("home-title").textContent = state.title || "Examen";
  renderSites();
  if (lastHomeTab !== active!.id) {
    // Pestaña nueva recién mostrada: buscador vacío (o lo que se escribió en la dirección) y foco.
    lastHomeTab = active!.id;
    q.value = pendingQuery ?? "";
    pendingQuery = null;
    sel = 0;
    home.querySelectorAll(".is-opening").forEach((x) => x.classList.remove("is-opening"));
    home.classList.remove("enter");
    void home.offsetWidth;
    home.classList.add("enter");
    requestAnimationFrame(() => q.focus());
  }
  renderResults();
}

q.addEventListener("input", () => { sel = 0; renderResults(); });
q.addEventListener("keydown", (e) => {
  if (e.key === "ArrowDown" && items.length) { e.preventDefault(); sel = (sel + 1) % items.length; markSel(); }
  else if (e.key === "ArrowUp" && items.length) { e.preventDefault(); sel = (sel - 1 + items.length) % items.length; markSel(); }
  else if (e.key === "Enter") {
    e.preventDefault();
    const it = items[sel];
    if (it) openUrl(it.url, e.ctrlKey);
    else if (q.value.trim()) showNotice("Ninguna web permitida coincide con lo que buscas.");
  } else if (e.key === "Escape") { q.value = ""; renderResults(); }
});

// ---------------------------------------------------------------------------------------------
// Barra de dirección y botones
// ---------------------------------------------------------------------------------------------
function render() {
  const active = state.tabs.find((t) => t.id === state.active);
  renderTabs();
  renderHome(active);
  if (document.activeElement !== address) address.value = active && !active.blank ? active.url : "";
  progress.classList.toggle("on", !!active?.loading && active.shown);
  document.querySelectorAll<HTMLButtonElement>("[data-act=back],[data-act=forward],[data-act=reload]").forEach((b) => (b.disabled = !!active?.blank));
}

$("nav").addEventListener("submit", (e) => {
  e.preventDefault();
  const text = address.value.trim();
  if (!text) return;
  const active = state.tabs.find((t) => t.id === state.active);
  if (!looksLikeUrl(text)) {
    // No es una dirección: se busca entre las webs permitidas en la página de inicio.
    address.blur();
    if (active?.blank) { q.value = text; sel = 0; renderResults(); q.focus(); }
    else { pendingQuery = text; void invoke("browser_new_tab", { url: null }); }
    return;
  }
  invoke("browser_go", { input: text })
    .then(() => address.blur())
    .catch((err) => showNotice(String(err)));
});
address.addEventListener("focus", () => address.select());
address.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    const active = state.tabs.find((t) => t.id === state.active);
    address.value = active && !active.blank ? active.url : "";
    address.blur();
  }
});
document.querySelectorAll<HTMLButtonElement>("[data-act]").forEach((b) => {
  b.onclick = () => void invoke("browser_action", { action: b.dataset.act }).catch((err) => showNotice(String(err)));
});
addBtn.onclick = () => void invoke("browser_new_tab", { url: null });
// Doble clic en el hueco de las pestañas: pestaña nueva, como en Chrome o Edge.
tabsEl.addEventListener("dblclick", (e) => { if (e.target === tabsEl) void invoke("browser_new_tab", { url: null }); });
new ResizeObserver(() => { if (performance.now() >= tracking) placeIndicator(false); }).observe(tabsEl);

void listen<State>("browser-state", (e) => { state = e.payload; render(); });
void listen<string>("browser-notice", (e) => showNotice(e.payload));
// La primera página ya está pintada: «Abriendo…» se completa y se desvanece, y entonces se enseña.
void listen<string>("browser-reveal", (e) => {
  const id = e.payload;
  const show = () => void invoke("browser_reveal", { id }).catch(() => {});
  if (id !== state.active || !opening.classList.contains("on") || reduced.matches) { show(); return; }
  opening.classList.add("done");
  setTimeout(show, 260);
});
void listen("browser-focus-address", () => {
  const active = state.tabs.find((t) => t.id === state.active);
  if (active?.blank) q.focus(); else { address.focus(); address.select(); }
});
void invoke<State>("browser_state").then((s) => { state = s; render(); ready(); });

/** Primera pantalla pintada (con sus fuentes): TestLock enseña la ventana, ya colocada. */
let readySent = false;
function ready() {
  if (readySent) return;
  readySent = true;
  const fonts = document.fonts?.ready ?? Promise.resolve();
  void Promise.race([fonts, new Promise((r) => setTimeout(r, 800))]).then(() =>
    requestAnimationFrame(() => requestAnimationFrame(() => { void invoke("browser_ready").catch(() => {}); })),
  );
}
