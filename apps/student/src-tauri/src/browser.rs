//! Navegador del examen con pestañas.
//!
//! Una ventana «exam» con una barra propia arriba (pestañas, atrás, recargar, dirección) y una vista
//! web por pestaña debajo. Todo lo que se abre (enlaces, ventanas nuevas, lo que se escribe en la
//! dirección) pasa por las normas del examen; lo demás no carga. Se puede abrir antes de que empiece
//! el examen para dejar las pestañas preparadas, y si la configuración cambia, las pestañas que ya no
//! están permitidas se cierran.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use serde_json::json;
use tauri::webview::{DownloadEvent, NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::window::WindowBuilder;
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewUrl, Window, WindowEvent};
use testlock_core::config::ExamConfig;

use crate::{inject_script, report, Shared};

/// Alto de la barra (pestañas + dirección), en píxeles lógicos.
const BAR_H: f64 = 84.0;
const WINDOW: &str = "exam";
const BAR: &str = "exam-bar";

#[derive(Clone, Serialize)]
pub struct Tab {
    id: String,
    title: String,
    url: String,
    loading: bool,
    /// Pestaña nueva: todavía no tiene vista web; la barra muestra la página de inicio del
    /// navegador (accesos a las webs permitidas y buscador).
    blank: bool,
    /// La vista web ya se enseña. Mientras su primera página carga, la vista espera fuera de la
    /// ventana (dibujándose) y la barra muestra «Abriendo…»: así nunca se ve una página en blanco
    /// a medio pintar.
    shown: bool,
}

#[derive(Clone, Serialize)]
pub struct Visit {
    title: String,
    url: String,
}

#[derive(Default)]
pub struct Tabs {
    next: u32,
    list: Vec<Tab>,
    active: Option<String>,
    folder: Option<PathBuf>,
    /// Versión de la configuración con la que se revisaron las pestañas por última vez.
    checked_version: u32,
    /// Direcciones de las pestañas cerradas (para Ctrl+Mayús+T), la última al final.
    closed: Vec<String>,
    /// Páginas visitadas en este examen, la más reciente primero (para el buscador).
    visited: Vec<Visit>,
}

#[derive(Clone, Serialize)]
struct Shortcut {
    url: String,
    host: String,
}

#[derive(Clone, Serialize)]
struct SearchSite {
    name: String,
    /// Dirección de búsqueda con `{q}` donde va lo buscado.
    url: String,
}

#[derive(Clone, Serialize)]
struct State {
    tabs: Vec<Tab>,
    active: Option<String>,
    start_url: Option<String>,
    title: String,
    shortcuts: Vec<Shortcut>,
    search: Vec<SearchSite>,
    history: Vec<Visit>,
}

/// Buscadores de webs conocidas: solo se ofrecen si el examen permite su dirección.
const SEARCH_SITES: &[(&str, &str)] = &[
    ("Google", "https://www.google.com/search?q={q}"),
    ("Bing", "https://www.bing.com/search?q={q}"),
    ("DuckDuckGo", "https://duckduckgo.com/?q={q}"),
    ("Wikipedia", "https://es.wikipedia.org/w/index.php?search={q}"),
    ("Documentación de Python", "https://docs.python.org/3/search.html?q={q}"),
    ("MDN Web Docs", "https://developer.mozilla.org/es/search?q={q}"),
    ("cppreference", "https://en.cppreference.com/mwiki/index.php?search={q}"),
    ("Microsoft Learn", "https://learn.microsoft.com/es-es/search/?terms={q}"),
    ("Stack Overflow", "https://stackoverflow.com/search?q={q}"),
    ("GitHub", "https://github.com/search?q={q}"),
    ("Diccionario de la RAE", "https://dle.rae.es/{q}"),
    ("WordReference", "https://www.wordreference.com/es/translation.asp?tranword={q}"),
    ("RiuNet", "https://riunet.upv.es/discover?query={q}"),
    ("Wolfram|Alpha", "https://www.wolframalpha.com/input?i={q}"),
    ("YouTube", "https://www.youtube.com/results?search_query={q}"),
];

/// Dominios que se permiten solo para que otra web funcione (inicio de sesión, archivos estáticos,
/// la UPV en general): nadie los abre a propósito, así que no salen como accesos directos. Si se
/// permite Gemini o Gmail, el alumno ve Gemini o Gmail, no accounts.google.com.
const HELPER_DOMAINS: &[&str] = &[
    "*.upv.es",
    "gstatic.com",
    "accounts.google.com",
    "apis.google.com",
    "ogs.google.com",
    "*.clients6.google.com",
    "fonts.googleapis.com",
    "googleusercontent.com",
    "login.microsoftonline.com",
    "aadcdn.msauth.net",
    "aadcdn.msftauth.net",
    "res.cdn.office.net",
    "*.officeapps.live.com",
];

fn is_helper(domain: &str) -> bool {
    let d = domain.trim().to_ascii_lowercase();
    HELPER_DOMAINS.iter().any(|h| *h == d)
}

/// Accesos directos de la página de inicio: la del examen y una por cada web permitida que el
/// alumno abriría por sí misma (sin los dominios auxiliares).
fn shortcuts(cfg: &ExamConfig) -> Vec<Shortcut> {
    let mut out: Vec<Shortcut> = Vec::new();
    let mut push = |url: String| {
        let Ok(u) = url.parse::<url::Url>() else { return };
        let host = u.host_str().unwrap_or("").trim_start_matches("www.").to_string();
        if !host.is_empty() && allowed(cfg, &u) && !out.iter().any(|s| s.host == host) {
            out.push(Shortcut { url: u.to_string(), host });
        }
    };
    push(cfg.browser.start_url.clone());
    let n = &cfg.network;
    let mut domains: Vec<&String> = n.allowed_domains.iter().chain(n.allowed_ai_domains.iter()).collect();
    if n.allow_ai {
        domains.extend(n.ai_domains.iter());
    }
    for d in domains.into_iter().filter(|d| !is_helper(d)) {
        let base = d.trim().trim_start_matches("*.").trim_start_matches('.').to_ascii_lowercase();
        if !base.contains('.') {
            continue;
        }
        // «upv.es» o «*.upv.es» → www.upv.es; un subdominio concreto se abre tal cual.
        let host = if d.trim().starts_with("*.") || base.matches('.').count() == 1 { format!("www.{base}") } else { base };
        push(format!("https://{host}/"));
    }
    out
}

fn search_sites(cfg: &ExamConfig) -> Vec<SearchSite> {
    SEARCH_SITES
        .iter()
        .filter(|(_, tpl)| tpl.replace("{q}", "x").parse::<url::Url>().map(|u| allowed(cfg, &u)).unwrap_or(false))
        .map(|(name, tpl)| SearchSite { name: name.to_string(), url: tpl.to_string() })
        .collect()
}

fn shared(app: &AppHandle) -> Arc<Shared> {
    app.state::<Arc<Shared>>().inner().clone()
}

/// Las normas que manda: las del examen; sin examen, las de prueba si se abrió el navegador de prueba.
fn current(app: &AppHandle) -> Option<ExamConfig> {
    let s = shared(app);
    let exam = s.config.lock().unwrap().clone();
    exam.or_else(|| s.browser_test.lock().unwrap().clone())
}

fn config(app: &AppHandle) -> Result<ExamConfig, String> {
    current(app).ok_or_else(|| "No hay ningún examen activo".to_string())
}

fn logical_size(w: &Window) -> (f64, f64) {
    let f = w.scale_factor().unwrap_or(1.0);
    w.inner_size().map(|s| (s.width as f64 / f, s.height as f64 / f)).unwrap_or((1280.0, 860.0))
}

fn state(app: &AppHandle) -> State {
    let s = shared(app);
    let cfg = current(app);
    let t = s.tabs.lock().unwrap();
    State {
        tabs: t.list.clone(),
        active: t.active.clone(),
        start_url: cfg.as_ref().map(|c| c.browser.start_url.clone()),
        title: cfg.as_ref().map(|c| c.title.clone()).unwrap_or_default(),
        shortcuts: cfg.as_ref().map(shortcuts).unwrap_or_default(),
        search: cfg.as_ref().map(search_sites).unwrap_or_default(),
        history: t.visited.clone(),
    }
}

/// Guarda una página visitada para el buscador de la página de inicio.
fn remember_visit(app: &AppHandle, url: &str, title: &str) {
    if !url.starts_with("http") {
        return;
    }
    let s = shared(app);
    let mut t = s.tabs.lock().unwrap();
    let title = if title.trim().is_empty() || title == "Cargando…" {
        t.visited.iter().find(|v| v.url == url).map(|v| v.title.clone()).unwrap_or_default()
    } else {
        title.to_string()
    };
    t.visited.retain(|v| v.url != url);
    t.visited.insert(0, Visit { title, url: url.to_string() });
    t.visited.truncate(80);
}

fn emit_state(app: &AppHandle) {
    let _ = app.emit_to(BAR, "browser-state", state(app));
}

fn notice(app: &AppHandle, text: &str) {
    let _ = app.emit_to(BAR, "browser-notice", text.to_string());
}

/// Coloca la barra y muestra solo la pestaña activa, ocupando el resto de la ventana. Si la
/// pestaña activa es nueva (sin vista web) o su primera página aún carga, la barra ocupa toda la
/// ventana (página de inicio o «Abriendo…») y la vista de esa pestaña espera fuera de la ventana,
/// visible para el sistema, de modo que se dibuja sin que el alumno vea el blanco intermedio.
fn layout(app: &AppHandle) {
    let Some(w) = app.get_window(WINDOW) else { return };
    let (lw, lh) = logical_size(&w);
    let s = shared(app);
    let tabs = s.tabs.lock().unwrap();
    let active = tabs.active.as_deref().and_then(|a| tabs.list.iter().find(|t| t.id == a));
    let cover = active.map(|t| t.blank || !t.shown).unwrap_or(true);
    let view_h = (lh - BAR_H).max(120.0);
    if let Some(bar) = app.get_webview(BAR) {
        let _ = bar.set_position(LogicalPosition::new(0.0, 0.0));
        let _ = bar.set_size(LogicalSize::new(lw, if cover { lh } else { BAR_H }));
        if cover {
            let _ = bar.set_focus();
        }
    }
    for t in &tabs.list {
        let Some(v) = app.get_webview(&t.id) else { continue };
        let is_active = tabs.active.as_deref() == Some(t.id.as_str());
        if is_active && t.shown {
            let _ = v.set_position(LogicalPosition::new(0.0, BAR_H));
            let _ = v.set_size(LogicalSize::new(lw, view_h));
            let _ = v.show();
            let _ = v.set_focus();
        } else if !t.shown {
            // Cargando su primera página: fuera de la ventana pero viva, con su tamaño final.
            let _ = v.set_position(LogicalPosition::new(0.0, lh + 64.0));
            let _ = v.set_size(LogicalSize::new(lw, view_h));
            let _ = v.show();
        } else {
            let _ = v.hide();
        }
    }
}

/// La primera página de la pestaña `id` ya está pintada: se enseña en su sitio. Sin efecto si ya
/// se enseñaba o si la pestaña se ha cerrado.
fn reveal(app: &AppHandle, id: &str) {
    let changed = {
        let s = shared(app);
        let mut t = s.tabs.lock().unwrap();
        match t.list.iter_mut().find(|x| x.id == id) {
            Some(tab) if !tab.blank && !tab.shown => {
                tab.shown = true;
                true
            }
            _ => false,
        }
    };
    if changed {
        layout(app);
        emit_state(app);
    }
}

/// Cuando la primera página de una pestaña termina de cargar, la barra cierra su «Abriendo…» (una
/// transición corta) y pide enseñarla; si la barra no contesta, se enseña igualmente.
fn ready_to_reveal(app: &AppHandle, id: &str, wait: Duration) {
    let a = app.clone();
    let id = id.to_string();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(wait).await;
        let pending = shared(&a).tabs.lock().unwrap().list.iter().any(|t| t.id == id && !t.blank && !t.shown);
        if !pending {
            return;
        }
        let _ = a.emit_to(BAR, "browser-reveal", id.clone());
        tokio::time::sleep(Duration::from_millis(450)).await;
        reveal(&a, &id);
    });
}

fn allowed(cfg: &ExamConfig, url: &url::Url) -> bool {
    match url.scheme() {
        "about" | "data" | "blob" => true,
        "https" | "http" => cfg.url_verdict(url.as_str()).allowed(),
        _ => false,
    }
}

fn update_tab(app: &AppHandle, id: &str, f: impl FnOnce(&mut Tab)) {
    {
        let s = shared(app);
        let mut t = s.tabs.lock().unwrap();
        if let Some(tab) = t.list.iter_mut().find(|x| x.id == id) {
            f(tab);
        }
    }
    emit_state(app);
}

/// SOLO PARA PRUEBAS: abre el navegador con unas normas de ejemplo, sin examen ni cortafuegos.
/// Permite PoliformaT, la documentación de Python, Wikipedia, MDN, GitHub, Gmail y Gemini (con sus
/// dominios auxiliares de Google, que no deben salir como accesos), y bloquea el resto.
pub async fn open_test(app: &AppHandle) -> Result<(), String> {
    if shared(app).config.lock().unwrap().is_some() {
        return open(app, None).await;
    }
    let mut cfg: ExamConfig = serde_json::from_value(json!({
        "schema": 1, "exam_id": "prueba-navegador", "version": 1, "issued_at": "2000-01-01T00:00:00Z",
        "title": "Prueba del navegador", "mode": "poliformat",
        "starts_at": "2000-01-01T00:00:00Z", "ends_at": "2000-01-01T00:00:00Z",
        "late_join_minutes": 15, "heartbeat_seconds": 10,
        "network": {
            "allowed_domains": ["poliformat.upv.es", "*.upv.es", "docs.python.org", "es.wikipedia.org", "developer.mozilla.org", "github.com", "mail.google.com",
                                "gstatic.com", "accounts.google.com", "apis.google.com", "ogs.google.com", "*.clients6.google.com", "fonts.googleapis.com", "googleusercontent.com"],
            "blocked_domains": [], "infrastructure_domains": [], "allow_ai": false,
            "ai_domains": ["chatgpt.com", "claude.ai", "gemini.google.com"], "allowed_ai_domains": ["gemini.google.com"]
        },
        "apps": { "mode": "denylist", "allowed": [], "forbidden": [], "kill_forbidden": false },
        "files": { "enforce": false, "exam_folder_name": "TestLock Examen" },
        "browser": { "kiosk": false, "start_url": "https://poliformat.upv.es/portal", "allow_clipboard": true, "allow_downloads": false,
                     "submission": { "url_patterns": [], "file_inputs": "input[type=file]", "submit_buttons": [] } },
        "detection": { "vm": "alert", "multi_monitor": "alert", "apple_intelligence": "alert" },
        "thresholds": { "focus_changes_per_5min": 20 }
    }))
    .map_err(|e| format!("Normas de prueba no válidas: {e}"))?;
    // De ahora a dentro de dos horas (sin depender de otra biblioteca de fechas).
    let since_2000 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.saturating_sub(Duration::from_secs(946_684_800)))
        .unwrap_or_default();
    cfg.issued_at = cfg.issued_at + since_2000;
    cfg.starts_at = cfg.issued_at;
    cfg.ends_at = cfg.issued_at + Duration::from_secs(2 * 3600);
    *shared(app).browser_test.lock().unwrap() = Some(cfg);
    open(app, None).await
}

/// Abre la ventana del navegador (o la trae delante si ya está abierta).
pub async fn open(app: &AppHandle, folder: Option<PathBuf>) -> Result<(), String> {
    if let Some(w) = app.get_window(WINDOW) {
        let _ = w.unminimize();
        let _ = w.set_focus();
        return Ok(());
    }
    let cfg = config(app)?;
    {
        let s = shared(app);
        let mut t = s.tabs.lock().unwrap();
        *t = Tabs { folder, checked_version: cfg.version, ..Default::default() };
    }
    // Ventana normal y maximizada: el alumno puede volver a TestLock (tiempo, entrega, terminar)
    // con Alt+Tab o la barra de tareas.
    // Oculta hasta que la barra ha pintado su primera pantalla (`browser_ready`): así no se ve la
    // ventana en blanco ni las vistas recolocándose. Se crea ya con el tamaño del área útil de la
    // pantalla de TestLock, para que al enseñarse maximizada no cambie de tamaño delante del alumno.
    let area = app
        .get_webview_window("main")
        .and_then(|m| m.current_monitor().ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten())
        .map(|m| {
            let f = m.scale_factor();
            let a = m.work_area();
            (a.position.x as f64 / f, a.position.y as f64 / f, a.size.width as f64 / f, a.size.height as f64 / f)
        });
    let mut b = WindowBuilder::new(app, WINDOW)
        .title(format!("{} — TestLock", cfg.title))
        .min_inner_size(760.0, 500.0)
        .maximized(true)
        .visible(false)
        // Sin la barra del sistema: la barra del navegador lleva sus propios botones junto a las pestañas.
        .decorations(false)
        .shadow(true);
    b = match area {
        Some((x, y, aw, ah)) => b.inner_size(aw.max(760.0), ah.max(500.0)).position(x, y),
        None => b.inner_size(1280.0, 860.0).center(),
    };
    let w = b.build().map_err(|e| e.to_string())?;
    let (lw, _) = logical_size(&w);
    let bar = w
        .add_child(WebviewBuilder::new(BAR, WebviewUrl::App("browser.html".into())), LogicalPosition::new(0.0, 0.0), LogicalSize::new(lw, BAR_H))
        .map_err(|e| e.to_string())?;
    hook_keys(app, &bar);
    new_tab(app, Some(cfg.browser.start_url.clone()))?;
    // Por si la barra no llega a avisar: la ventana se enseña igualmente.
    let late = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(3000)).await;
        show_window(&late);
    });

    let ev_app = app.clone();
    w.on_window_event(move |ev| match ev {
        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
            let a = ev_app.clone();
            tauri::async_runtime::spawn(async move { layout(&a) });
        }
        WindowEvent::Destroyed => {
            *shared(&ev_app).tabs.lock().unwrap() = Tabs::default();
            *shared(&ev_app).browser_test.lock().unwrap() = None;
        }
        WindowEvent::Focused(focused) => on_focus(ev_app.clone(), *focused),
        _ => {}
    });
    Ok(())
}

/// Cambiar entre el navegador del examen y la ventana de TestLock no es salir del examen: solo se
/// informa cuando el foco se va a otra aplicación, y la vuelta solo si antes se informó la salida.
fn on_focus(app: AppHandle, focused: bool) {
    tauri::async_runtime::spawn(async move {
        let s = shared(&app);
        if focused {
            if std::mem::replace(&mut *s.left.lock().unwrap(), false) {
                report("focus_change", json!({ "window": "exam", "focused": true })).await;
            }
            return;
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
        let ours = app.windows().values().any(|w| w.is_focused().unwrap_or(false));
        // Solo una vez por salida (la ventana y sus vistas pueden avisar a la vez).
        if !ours && !std::mem::replace(&mut *s.left.lock().unwrap(), true) {
            report("focus_change", json!({ "window": "exam", "focused": false })).await;
        }
    });
}

/// Abre una pestaña nueva (sin comprobar la dirección: quien llama ya lo ha hecho). Sin dirección,
/// la pestaña muestra la página de inicio del navegador.
/// No se puede llamar desde el hilo principal: `add_child` espera a que este lo procese.
fn new_tab(app: &AppHandle, url: Option<String>) -> Result<String, String> {
    let parsed = match url {
        Some(u) => Some(u.parse::<url::Url>().map_err(|_| "Dirección no válida".to_string())?),
        None => None,
    };
    app.get_window(WINDOW).ok_or("La ventana del examen no está abierta.")?;
    let id = {
        let s = shared(app);
        let mut t = s.tabs.lock().unwrap();
        t.next += 1;
        let id = format!("tab-{}", t.next);
        // Siempre al final de la fila.
        let at = t.list.len();
        t.list.insert(
            at,
            Tab {
                id: id.clone(),
                title: if parsed.is_some() { "Cargando…".into() } else { "Nueva pestaña".into() },
                url: parsed.as_ref().map(|u| u.to_string()).unwrap_or_default(),
                loading: parsed.is_some(),
                blank: parsed.is_none(),
                shown: false,
            },
        );
        t.active = Some(id.clone());
        id
    };
    if let Some(u) = parsed {
        spawn_view(app, &id, u)?;
    }
    layout(app);
    emit_state(app);
    Ok(id)
}

/// Crea la vista web de una pestaña y la deja cargando `parsed`.
fn spawn_view(app: &AppHandle, id: &str, parsed: url::Url) -> Result<(), String> {
    let cfg = config(app)?;
    let w = app.get_window(WINDOW).ok_or("La ventana del examen no está abierta.")?;
    let folder = shared(app).tabs.lock().unwrap().folder.clone();
    let id = id.to_string();

    let nav_app = app.clone();
    let popup_app = app.clone();
    let title_app = app.clone();
    let load_app = app.clone();
    let dl_cfg = cfg.clone();
    let builder = WebviewBuilder::new(&id, WebviewUrl::External(parsed.clone()))
        .initialization_script(&inject_script(&cfg))
        .on_navigation(move |url| {
            let cfg = current(&nav_app);
            let ok = cfg.as_ref().map(|c| allowed(c, url)).unwrap_or(false);
            let href = url.to_string();
            let kind = if ok { "url_visit" } else { "url_blocked" };
            tauri::async_runtime::spawn(async move { report(kind, json!({ "url": href, "source": "exam_browser" })).await });
            if !ok {
                notice(&nav_app, "Esa web no está permitida en este examen.");
            }
            ok
        })
        // Enlaces que abren otra ventana (target=_blank, window.open): se abren en una pestaña nueva.
        .on_new_window(move |url, _features| {
            let a = popup_app.clone();
            let u = url.to_string();
            tauri::async_runtime::spawn(async move {
                let _ = open_checked(&a, &u);
            });
            NewWindowResponse::Deny
        })
        .on_document_title_changed(move |wv, title| {
            let label = wv.label().to_string();
            let url = wv.url().map(|u| u.to_string()).unwrap_or_default();
            remember_visit(&title_app, &url, &title);
            update_tab(&title_app, &label, |t| t.title = title);
        })
        .on_page_load(move |wv, payload| {
            let label = wv.label().to_string();
            let url = payload.url().to_string();
            let loading = matches!(payload.event(), PageLoadEvent::Started);
            if !loading {
                let title = shared(&load_app).tabs.lock().unwrap().list.iter().find(|t| t.id == label).map(|t| t.title.clone()).unwrap_or_default();
                remember_visit(&load_app, &url, &title);
            }
            update_tab(&load_app, &label, |t| {
                t.url = url;
                t.loading = loading;
            });
            if !loading {
                ready_to_reveal(&load_app, &label, Duration::ZERO);
            }
        })
        .on_download(move |_webview, event| match event {
            DownloadEvent::Requested { url, destination } => {
                if !dl_cfg.browser.allow_downloads {
                    let u = url.to_string();
                    tauri::async_runtime::spawn(async move { report("url_blocked", json!({ "url": u, "reason": "download" })).await });
                    return false;
                }
                // Lo descargado va a la carpeta del examen (cuenta como permitido).
                if let (Some(folder), Some(name)) = (&folder, destination.file_name().map(|n| n.to_owned())) {
                    let _ = std::fs::create_dir_all(folder);
                    *destination = folder.join(name);
                }
                true
            }
            DownloadEvent::Finished { url, path, success } => {
                if success {
                    let name = path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string());
                    let u = url.to_string();
                    let p = path.map(|p| p.to_string_lossy().to_string());
                    tauri::async_runtime::spawn(async move { report("download", json!({ "url": u, "name": name, "path": p })).await });
                }
                true
            }
            _ => true,
        });

    // Nace fuera de la ventana: `layout` la trae cuando su primera página ya se ha pintado (o, si
    // la web tarda mucho, a los pocos segundos, para que el alumno vea cómo avanza).
    let (lw, lh) = logical_size(&w);
    let view = w
        .add_child(builder, LogicalPosition::new(0.0, lh + 64.0), LogicalSize::new(lw, (lh - BAR_H).max(120.0)))
        .map_err(|e| e.to_string())?;
    hook_keys(app, &view);
    ready_to_reveal(app, &id, Duration::from_millis(4000));
    Ok(())
}

/// Lleva la pestaña activa a `u` (ya comprobada). Si es una pestaña nueva, crea su vista web.
fn navigate_active(app: &AppHandle, u: url::Url) -> Result<(), String> {
    let (id, blank) = {
        let s = shared(app);
        let mut t = s.tabs.lock().unwrap();
        let id = t.active.clone().ok_or("No hay ninguna pestaña abierta.")?;
        let tab = t.list.iter_mut().find(|x| x.id == id).ok_or("No hay ninguna pestaña abierta.")?;
        let blank = tab.blank;
        if blank {
            tab.blank = false;
            tab.shown = false;
            tab.loading = true;
            tab.title = "Cargando…".into();
            tab.url = u.to_string();
        }
        (id, blank)
    };
    if blank {
        spawn_view(app, &id, u)?;
        layout(app);
        emit_state(app);
        Ok(())
    } else {
        app.get_webview(&id).ok_or("No hay ninguna pestaña abierta.")?.navigate(u).map_err(|e| e.to_string())
    }
}

/// Abre una dirección en una pestaña nueva si las normas la permiten.
fn open_checked(app: &AppHandle, url: &str) -> Result<(), String> {
    let cfg = config(app)?;
    let parsed: url::Url = url.parse().map_err(|_| "Dirección no válida".to_string())?;
    if !allowed(&cfg, &parsed) {
        let u = url.to_string();
        tauri::async_runtime::spawn(async move { report("url_blocked", json!({ "url": u, "source": "exam_browser" })).await });
        notice(app, "Esa web no está permitida en este examen.");
        return Err("Esa web no está permitida en este examen.".into());
    }
    new_tab(app, Some(parsed.to_string())).map(|_| ())
}

/// Lo que el alumno escribe en la barra: una dirección (con o sin https://).
fn normalize(input: &str) -> Option<url::Url> {
    let s = input.trim();
    if s.is_empty() || s.contains(' ') {
        return None;
    }
    let with_scheme = if s.contains("://") { s.to_string() } else { format!("https://{s}") };
    let u: url::Url = with_scheme.parse().ok()?;
    u.host_str()?.contains('.').then_some(u)
}

fn active_webview(app: &AppHandle) -> Option<tauri::Webview> {
    let id = shared(app).tabs.lock().unwrap().active.clone()?;
    app.get_webview(&id)
}

/// Si la configuración cambia (o empieza el examen con otra versión), cierra las pestañas que ya
/// no están permitidas.
pub fn recheck(app: &AppHandle) {
    let Ok(cfg) = config(app) else { return };
    let to_close: Vec<String> = {
        let s = shared(app);
        let mut t = s.tabs.lock().unwrap();
        if t.list.is_empty() || t.checked_version == cfg.version {
            return;
        }
        t.checked_version = cfg.version;
        t.list
            .iter()
            .filter(|tab| tab.url.parse::<url::Url>().map(|u| !allowed(&cfg, &u)).unwrap_or(false))
            .map(|tab| tab.id.clone())
            .collect()
    };
    if to_close.is_empty() {
        return;
    }
    let a = app.clone();
    tauri::async_runtime::spawn(async move {
        for id in &to_close {
            let _ = close_tab(&a, id);
        }
        notice(&a, "Hemos cerrado las pestañas que no están permitidas en este examen.");
    });
}

fn close_tab(app: &AppHandle, id: &str) -> Result<(), String> {
    let empty = {
        let s = shared(app);
        let mut t = s.tabs.lock().unwrap();
        let Some(i) = t.list.iter().position(|x| x.id == id) else { return Ok(()) };
        let gone = t.list.remove(i);
        if !gone.blank && gone.url.starts_with("http") {
            t.closed.push(gone.url);
            if t.closed.len() > 25 {
                t.closed.remove(0);
            }
        }
        if t.active.as_deref() == Some(id) {
            t.active = t.list.get(i.min(t.list.len().saturating_sub(1))).map(|x| x.id.clone());
        }
        t.list.is_empty()
    };
    if let Some(v) = app.get_webview(id) {
        let _ = v.close();
    }
    if empty {
        let start = config(app)?.browser.start_url;
        new_tab(app, Some(start))?;
    } else {
        layout(app);
        emit_state(app);
    }
    Ok(())
}

/// Vuelve a cargar la página de inicio en la pestaña activa (si se ha quedado en blanco o en negro).
pub fn reload_home(app: &AppHandle) -> Result<(), String> {
    let w = app.get_window(WINDOW).ok_or("La ventana del examen no está abierta.")?;
    let start: url::Url = config(app)?.browser.start_url.parse().map_err(|_| "URL de inicio no válida")?;
    navigate_active(app, start)?;
    let _ = w.unminimize();
    let _ = w.set_focus();
    Ok(())
}

pub fn close(app: &AppHandle) {
    if let Some(w) = app.get_window(WINDOW) {
        let _ = w.destroy();
    }
    *shared(app).tabs.lock().unwrap() = Tabs::default();
}

// ---------------------------------------------------------------------------------------------
// Comandos de la barra (solo los puede llamar la barra local, no las webs)
// ---------------------------------------------------------------------------------------------

#[tauri::command]
pub async fn browser_state(app: AppHandle) -> Result<serde_json::Value, String> {
    serde_json::to_value(state(&app)).map_err(|e| e.to_string())
}

fn select(app: &AppHandle, id: String) {
    shared(app).tabs.lock().unwrap().active = Some(id);
    layout(app);
    emit_state(app);
}

#[tauri::command]
pub async fn browser_select(app: AppHandle, id: String) -> Result<(), String> {
    select(&app, id);
    Ok(())
}

#[tauri::command]
pub async fn browser_close_tab(app: AppHandle, id: String) -> Result<(), String> {
    close_tab(&app, &id)
}

#[tauri::command]
pub async fn browser_new_tab(app: AppHandle, url: Option<String>) -> Result<(), String> {
    match url.as_deref().and_then(normalize) {
        Some(u) => open_checked(&app, u.as_str()),
        None => new_tab(&app, None).map(|_| ()),
    }
}

#[tauri::command]
pub async fn browser_go(app: AppHandle, input: String) -> Result<(), String> {
    let u = normalize(&input).ok_or("Escribe una dirección web, por ejemplo poliformat.upv.es")?;
    let cfg = config(&app)?;
    if !allowed(&cfg, &u) {
        let s = u.to_string();
        tauri::async_runtime::spawn(async move { report("url_blocked", json!({ "url": s, "source": "exam_browser" })).await });
        return Err("Esa web no está permitida en este examen.".into());
    }
    navigate_active(&app, u)
}

/// La barra ya ha cerrado su «Abriendo…»: se enseña la pestaña.
#[tauri::command]
pub async fn browser_reveal(app: AppHandle, id: String) -> Result<(), String> {
    reveal(&app, &id);
    Ok(())
}

/// Enseña la ventana del navegador si aún está oculta (ya colocada y pintada).
fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_window(WINDOW) {
        if !w.is_visible().unwrap_or(true) {
            let _ = w.show();
            let _ = w.set_focus();
            layout(app);
        }
    }
}

/// La barra ha pintado su primera pantalla: se enseña la ventana.
#[tauri::command]
pub async fn browser_ready(app: AppHandle) -> Result<(), String> {
    show_window(&app);
    Ok(())
}

/// Color de fondo de la barra (el de su tema), para que al crecer hasta ocupar la ventana no se
/// vea ni un instante de blanco antes de que se pinte la página de inicio.
#[tauri::command]
pub async fn browser_background(app: AppHandle, color: String) -> Result<(), String> {
    let hex = color.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return Err("Color no válido".into());
    }
    let n = u32::from_str_radix(hex, 16).map_err(|_| "Color no válido".to_string())?;
    let c = tauri::webview::Color((n >> 16) as u8, (n >> 8) as u8, n as u8, 255);
    if let Some(bar) = app.get_webview(BAR) {
        let _ = bar.set_background_color(Some(c));
    }
    if let Some(w) = app.get_window(WINDOW) {
        let _ = w.set_background_color(Some(c));
    }
    Ok(())
}

#[tauri::command]
pub async fn browser_action(app: AppHandle, action: String) -> Result<(), String> {
    if action == "home" {
        return reload_home(&app);
    }
    if active_webview(&app).is_none() {
        return Ok(()); // pestaña nueva: no hay nada que recargar ni historial
    }
    let js = match action.as_str() {
        "back" => "history.back()",
        "forward" => "history.forward()",
        "reload" => "location.reload()",
        _ => return Err("Acción desconocida".into()),
    };
    active_webview(&app).ok_or("No hay ninguna pestaña abierta.")?.eval(js).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------------------------
// Atajos de teclado (Ctrl+T, Ctrl+W, Ctrl+Tab…): WebView2 los avisa antes que la página, así que
// funcionan en cualquier web y en la barra, y la página no los ve.
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Key {
    NewTab,
    CloseTab,
    Next,
    Prev,
    Index(usize),
    Last,
    Reopen,
    Address,
    Home,
    Reload,
    Back,
    Forward,
}

/// Traduce una tecla con sus modificadores. `repeat`: la tecla sigue pulsada (no abre ni cierra
/// pestañas en bucle, pero sí deja pasar de una a otra).
fn key_for(vk: u32, ctrl: bool, shift: bool, alt: bool, repeat: bool) -> Option<Key> {
    let once = |k: Key| (!repeat).then_some(k);
    match (ctrl, alt) {
        (true, false) => match vk {
            0x54 if shift => once(Key::Reopen),       // Ctrl+Mayús+T
            0x54 | 0x4E => once(Key::NewTab),         // Ctrl+T, Ctrl+N
            0x57 | 0x73 => once(Key::CloseTab),       // Ctrl+W, Ctrl+F4
            0x09 if shift => Some(Key::Prev),         // Ctrl+Mayús+Tab
            0x09 | 0x22 => Some(Key::Next),           // Ctrl+Tab, Ctrl+AvPág
            0x21 => Some(Key::Prev),                  // Ctrl+RePág
            0x31..=0x38 => Some(Key::Index((vk - 0x31) as usize)), // Ctrl+1…8
            0x61..=0x68 => Some(Key::Index((vk - 0x61) as usize)), // teclado numérico
            0x39 | 0x69 => Some(Key::Last),           // Ctrl+9
            0x4C => once(Key::Address),               // Ctrl+L
            0x52 => once(Key::Reload),                // Ctrl+R (y Ctrl+Mayús+R)
            _ => None,
        },
        (false, true) => match vk {
            0x44 => once(Key::Address), // Alt+D
            0x24 => once(Key::Home),    // Alt+Inicio
            0x25 => once(Key::Back),    // Alt+←
            0x27 => once(Key::Forward), // Alt+→
            _ => None,
        },
        (false, false) if vk == 0x75 && !shift => once(Key::Address), // F6
        (_, false) if vk == 0x74 => once(Key::Reload),                  // F5, Ctrl+F5
        (false, false) if vk == 0xA6 => once(Key::Back),               // tecla Atrás del ratón/teclado
        (false, false) if vk == 0xA7 => once(Key::Forward),
        _ => None,
    }
}

fn run_key(app: &AppHandle, key: Key) {
    let (ids, active) = {
        let s = shared(app);
        let t = s.tabs.lock().unwrap();
        (t.list.iter().map(|x| x.id.clone()).collect::<Vec<_>>(), t.active.clone())
    };
    let pos = active.as_ref().and_then(|a| ids.iter().position(|x| x == a)).unwrap_or(0);
    let pick = |i: usize| ids.get(i).cloned();
    match key {
        Key::NewTab => {
            let _ = new_tab(app, None);
        }
        Key::CloseTab => {
            if let Some(id) = active {
                let _ = close_tab(app, &id);
            }
        }
        Key::Next if !ids.is_empty() => select(app, pick((pos + 1) % ids.len()).unwrap()),
        Key::Prev if !ids.is_empty() => select(app, pick((pos + ids.len() - 1) % ids.len()).unwrap()),
        Key::Index(i) => {
            if let Some(id) = pick(i) {
                select(app, id)
            }
        }
        Key::Last => {
            if let Some(id) = ids.last().cloned() {
                select(app, id)
            }
        }
        Key::Reopen => {
            let url = shared(app).tabs.lock().unwrap().closed.pop();
            if let Some(u) = url {
                let _ = open_checked(app, &u);
            }
        }
        Key::Address => {
            if let Some(bar) = app.get_webview(BAR) {
                let _ = bar.set_focus();
            }
            let _ = app.emit_to(BAR, "browser-focus-address", ());
        }
        Key::Home => {
            let _ = reload_home(app);
        }
        Key::Reload | Key::Back | Key::Forward => {
            let js = match key {
                Key::Reload => "location.reload()",
                Key::Back => "history.back()",
                _ => "history.forward()",
            };
            if let Some(v) = active_webview(app) {
                let _ = v.eval(js);
            }
        }
        _ => {}
    }
}

#[cfg(windows)]
fn hook_keys(app: &AppHandle, view: &tauri::Webview) {
    use webview2_com::AcceleratorKeyPressedEventHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN, COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN,
        COREWEBVIEW2_PHYSICAL_KEY_STATUS,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState;

    let app = app.clone();
    let _ = view.with_webview(move |pw| unsafe {
        let pressed = |vk: i32| GetKeyState(vk) < 0;
        let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
            args.KeyEventKind(&mut kind)?;
            if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN {
                return Ok(());
            }
            let mut vk = 0u32;
            args.VirtualKey(&mut vk)?;
            let mut status = COREWEBVIEW2_PHYSICAL_KEY_STATUS::default();
            args.PhysicalKeyStatus(&mut status)?;
            let repeat = status.WasKeyDown.as_bool();
            if let Some(key) = key_for(vk, pressed(0x11), pressed(0x10), pressed(0x12), repeat) {
                args.SetHandled(true)?;
                let a = app.clone();
                // Fuera del hilo principal: abrir una pestaña espera a que este cree la vista.
                tauri::async_runtime::spawn(async move { run_key(&a, key) });
            }
            Ok(())
        }));
        let mut token = 0i64;
        let _ = pw.controller().add_AcceleratorKeyPressed(&handler, &mut token);
    });
}

#[cfg(not(windows))]
fn hook_keys(_app: &AppHandle, _view: &tauri::Webview) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helper_domains_are_not_shortcuts() {
        assert!(is_helper("accounts.google.com"));
        assert!(is_helper("*.upv.es"));
        assert!(is_helper(" GSTATIC.com "));
        assert!(!is_helper("gemini.google.com"));
        assert!(!is_helper("mail.google.com"));
        assert!(!is_helper("poliformat.upv.es"));
    }

    #[test]
    fn shortcuts_map_like_a_browser() {
        assert_eq!(key_for(0x54, true, false, false, false), Some(Key::NewTab));
        assert_eq!(key_for(0x54, true, false, false, true), None);
        assert_eq!(key_for(0x54, true, true, false, false), Some(Key::Reopen));
        assert_eq!(key_for(0x57, true, false, false, false), Some(Key::CloseTab));
        assert_eq!(key_for(0x09, true, false, false, true), Some(Key::Next));
        assert_eq!(key_for(0x09, true, true, false, false), Some(Key::Prev));
        assert_eq!(key_for(0x33, true, false, false, false), Some(Key::Index(2)));
        assert_eq!(key_for(0x39, true, false, false, false), Some(Key::Last));
        assert_eq!(key_for(0x44, false, false, true, false), Some(Key::Address));
        assert_eq!(key_for(0x52, true, false, false, false), Some(Key::Reload));
        assert_eq!(key_for(0x74, false, false, false, false), Some(Key::Reload));
        assert_eq!(key_for(0x25, false, false, true, false), Some(Key::Back));
        assert_eq!(key_for(0x27, false, false, true, false), Some(Key::Forward));
        assert_eq!(key_for(0x43, true, false, false, false), None); // Ctrl+C sigue siendo de la página
        assert_eq!(key_for(0x54, true, false, true, false), None); // AltGr (Ctrl+Alt) no es un atajo
    }
}