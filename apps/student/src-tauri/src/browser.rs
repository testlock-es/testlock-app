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
}

#[derive(Default)]
pub struct Tabs {
    next: u32,
    list: Vec<Tab>,
    active: Option<String>,
    folder: Option<PathBuf>,
    /// Versión de la configuración con la que se revisaron las pestañas por última vez.
    checked_version: u32,
}

#[derive(Clone, Serialize)]
struct State {
    tabs: Vec<Tab>,
    active: Option<String>,
    start_url: Option<String>,
}

fn shared(app: &AppHandle) -> Arc<Shared> {
    app.state::<Arc<Shared>>().inner().clone()
}

fn config(app: &AppHandle) -> Result<ExamConfig, String> {
    shared(app).config.lock().unwrap().clone().ok_or_else(|| "No hay ningún examen activo".to_string())
}

fn logical_size(w: &Window) -> (f64, f64) {
    let f = w.scale_factor().unwrap_or(1.0);
    w.inner_size().map(|s| (s.width as f64 / f, s.height as f64 / f)).unwrap_or((1280.0, 860.0))
}

fn state(app: &AppHandle) -> State {
    let s = shared(app);
    let t = s.tabs.lock().unwrap();
    let start = s.config.lock().unwrap().as_ref().map(|c| c.browser.start_url.clone());
    State { tabs: t.list.clone(), active: t.active.clone(), start_url: start }
}

fn emit_state(app: &AppHandle) {
    let _ = app.emit_to(BAR, "browser-state", state(app));
}

fn notice(app: &AppHandle, text: &str) {
    let _ = app.emit_to(BAR, "browser-notice", text.to_string());
}

/// Coloca la barra y muestra solo la pestaña activa, ocupando el resto de la ventana.
fn layout(app: &AppHandle) {
    let Some(w) = app.get_window(WINDOW) else { return };
    let (lw, lh) = logical_size(&w);
    if let Some(bar) = app.get_webview(BAR) {
        let _ = bar.set_position(LogicalPosition::new(0.0, 0.0));
        let _ = bar.set_size(LogicalSize::new(lw, BAR_H));
    }
    let s = shared(app);
    let tabs = s.tabs.lock().unwrap();
    for t in &tabs.list {
        let Some(v) = app.get_webview(&t.id) else { continue };
        if tabs.active.as_deref() == Some(t.id.as_str()) {
            let _ = v.set_position(LogicalPosition::new(0.0, BAR_H));
            let _ = v.set_size(LogicalSize::new(lw, (lh - BAR_H).max(120.0)));
            let _ = v.show();
            let _ = v.set_focus();
        } else {
            let _ = v.hide();
        }
    }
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
    let w = WindowBuilder::new(app, WINDOW)
        .title(format!("{} — TestLock", cfg.title))
        .inner_size(1280.0, 860.0)
        .min_inner_size(760.0, 500.0)
        .maximized(true)
        .center()
        .build()
        .map_err(|e| e.to_string())?;
    let (lw, _) = logical_size(&w);
    w.add_child(WebviewBuilder::new(BAR, WebviewUrl::App("browser.html".into())), LogicalPosition::new(0.0, 0.0), LogicalSize::new(lw, BAR_H))
        .map_err(|e| e.to_string())?;
    new_tab(app, cfg.browser.start_url.clone())?;

    let ev_app = app.clone();
    w.on_window_event(move |ev| match ev {
        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
            let a = ev_app.clone();
            tauri::async_runtime::spawn(async move { layout(&a) });
        }
        WindowEvent::Destroyed => {
            *shared(&ev_app).tabs.lock().unwrap() = Tabs::default();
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

/// Abre una pestaña nueva (sin comprobar la dirección: quien llama ya lo ha hecho).
/// No se puede llamar desde el hilo principal: `add_child` espera a que este lo procese.
fn new_tab(app: &AppHandle, url: String) -> Result<String, String> {
    let cfg = config(app)?;
    let parsed: url::Url = url.parse().map_err(|_| "Dirección no válida".to_string())?;
    let w = app.get_window(WINDOW).ok_or("La ventana del examen no está abierta.")?;
    let (id, folder) = {
        let s = shared(app);
        let mut t = s.tabs.lock().unwrap();
        t.next += 1;
        (format!("tab-{}", t.next), t.folder.clone())
    };

    let nav_app = app.clone();
    let popup_app = app.clone();
    let title_app = app.clone();
    let load_app = app.clone();
    let dl_cfg = cfg.clone();
    let builder = WebviewBuilder::new(&id, WebviewUrl::External(parsed.clone()))
        .initialization_script(&inject_script(&cfg))
        .on_navigation(move |url| {
            let cfg = shared(&nav_app).config.lock().unwrap().clone();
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
            update_tab(&title_app, &label, |t| t.title = title);
        })
        .on_page_load(move |wv, payload| {
            let label = wv.label().to_string();
            let url = payload.url().to_string();
            let loading = matches!(payload.event(), PageLoadEvent::Started);
            update_tab(&load_app, &label, |t| {
                t.url = url;
                t.loading = loading;
            });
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

    {
        let s = shared(app);
        let mut t = s.tabs.lock().unwrap();
        t.list.push(Tab { id: id.clone(), title: "Cargando…".into(), url: parsed.to_string(), loading: true });
        t.active = Some(id.clone());
    }
    let (lw, lh) = logical_size(&w);
    w.add_child(builder, LogicalPosition::new(0.0, BAR_H), LogicalSize::new(lw, (lh - BAR_H).max(120.0)))
        .map_err(|e| e.to_string())?;
    layout(app);
    emit_state(app);
    Ok(id)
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
    new_tab(app, parsed.to_string()).map(|_| ())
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
        t.list.remove(i);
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
        new_tab(app, start)?;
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
    let v = active_webview(app).ok_or("No hay ninguna pestaña abierta.")?;
    v.navigate(start).map_err(|e| e.to_string())?;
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

#[tauri::command]
pub async fn browser_select(app: AppHandle, id: String) -> Result<(), String> {
    shared(&app).tabs.lock().unwrap().active = Some(id);
    layout(&app);
    emit_state(&app);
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
        None => {
            let start = config(&app)?.browser.start_url;
            new_tab(&app, start).map(|_| ())
        }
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
    let v = active_webview(&app).ok_or("No hay ninguna pestaña abierta.")?;
    v.navigate(u).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn browser_action(app: AppHandle, action: String) -> Result<(), String> {
    if action == "home" {
        return reload_home(&app);
    }
    let js = match action.as_str() {
        "back" => "history.back()",
        "forward" => "history.forward()",
        "reload" => "location.reload()",
        _ => return Err("Acción desconocida".into()),
    };
    active_webview(&app).ok_or("No hay ninguna pestaña abierta.")?.eval(js).map_err(|e| e.to_string())
}
