//! Aplicación del alumno: interfaz + navegador de examen. No tiene privilegios: todo lo que
//! bloquea o registra el sistema lo hace el servicio `testlock-agent`, al que habla por IPC local.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::webview::DownloadEvent;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use testlock_core::config::ExamConfig;

mod guard;

// ---------------------------------------------------------------------------------------------
// Cliente IPC del agente
// ---------------------------------------------------------------------------------------------

#[derive(Deserialize)]
struct IpcInfo {
    port: u16,
    token: String,
}

fn shared_dir() -> PathBuf {
    if let Ok(p) = std::env::var("TESTLOCK_SHARED_DIR") {
        return PathBuf::from(p);
    }
    if cfg!(target_os = "windows") {
        PathBuf::from(std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into())).join(r"TestLock\shared")
    } else if cfg!(target_os = "macos") {
        PathBuf::from("/Users/Shared/TestLock")
    } else {
        PathBuf::from("/run/testlock")
    }
}

const AGENT_DOWN: &str = "El servicio de TestLock no está en marcha. Reinstala la aplicación o reinicia el equipo.";

async fn agent_call(method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
    let text = std::fs::read_to_string(shared_dir().join("ipc.json")).map_err(|_| AGENT_DOWN.to_string())?;
    let info: IpcInfo = serde_json::from_str(&text).map_err(|_| AGENT_DOWN.to_string())?;
    let client = reqwest::Client::builder().timeout(Duration::from_secs(60)).build().map_err(|e| e.to_string())?;
    let url = format!("http://127.0.0.1:{}{}", info.port, path);
    let req = if method == "GET" { client.get(url) } else { client.post(url).json(&body.unwrap_or(json!({}))) };
    let res = req.header("X-TestLock-Token", info.token).send().await.map_err(|_| AGENT_DOWN.to_string())?;
    let ok = res.status().is_success();
    let value: Value = res.json().await.map_err(|e| e.to_string())?;
    if ok {
        Ok(value)
    } else {
        Err(value.get("error").and_then(|v| v.as_str()).unwrap_or("Error del agente").to_string())
    }
}

/// Última configuración conocida (para decidir la navegación sin esperar al agente).
#[derive(Default)]
struct Shared {
    config: Mutex<Option<ExamConfig>>,
    displays: Mutex<Option<usize>>,
    desktops: Mutex<Option<usize>>,
    /// El alumno ha salido del navegador del examen a otra aplicación (no a TestLock).
    left: Mutex<bool>,
}

fn remember_config(app: &AppHandle, status: &Value) {
    let cfg: Option<ExamConfig> = status.get("config").cloned().and_then(|c| serde_json::from_value(c).ok());
    *app.state::<Arc<Shared>>().config.lock().unwrap() = cfg;
}

async fn report(kind: &str, payload: Value) {
    let _ = agent_call("POST", "/event", Some(json!({ "kind": kind, "payload": payload }))).await;
}

// ---------------------------------------------------------------------------------------------
// Comandos de la interfaz
// ---------------------------------------------------------------------------------------------

#[tauri::command]
async fn agent_status(app: AppHandle) -> Result<Value, String> {
    let st = agent_call("GET", "/status", None).await?;
    remember_config(&app, &st);
    Ok(st)
}

#[tauri::command]
async fn agent_device() -> Result<Value, String> {
    agent_call("GET", "/device", None).await
}

#[derive(Deserialize, Serialize)]
struct StartArgs {
    server: Value,
    session_id: String,
    token: String,
    student_name: String,
    last_seq: u64,
    last_hash: String,
    extra_minutes: u32,
    config: Value,
}

fn home_dir() -> String {
    std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default()
}

fn os_user() -> Option<String> {
    std::env::var("USER").or_else(|_| std::env::var("USERNAME")).ok()
}

#[tauri::command]
fn system_user() -> Value {
    json!({ "user": os_user(), "home": home_dir() })
}

#[tauri::command]
async fn agent_start(app: AppHandle, args: StartArgs) -> Result<Value, String> {
    let mut body = serde_json::to_value(&args).map_err(|e| e.to_string())?;
    body["os_user"] = json!(os_user());
    body["home_dir"] = json!(home_dir());
    let st = agent_call("POST", "/session/start", Some(body)).await?;
    remember_config(&app, &st);
    Ok(st)
}

#[tauri::command]
async fn agent_inventory() -> Result<Value, String> {
    agent_call("POST", "/inventory", None).await
}

#[tauri::command]
async fn agent_receipt(paths: Vec<String>) -> Result<Value, String> {
    agent_call("POST", "/receipt", Some(json!({ "paths": paths }))).await
}

#[tauri::command]
async fn agent_log() -> Result<Value, String> {
    agent_call("GET", "/log", None).await
}

#[tauri::command]
async fn agent_finish(app: AppHandle) -> Result<Value, String> {
    if let Some(w) = app.get_webview_window("exam") {
        let _ = w.destroy();
    }
    agent_call("POST", "/finish", Some(json!({ "reason": "student" }))).await
}

#[tauri::command]
async fn agent_event(kind: String, payload: Value) -> Result<(), String> {
    agent_call("POST", "/event", Some(json!({ "kind": kind, "payload": payload }))).await.map(|_| ())
}

#[tauri::command]
fn save_text_file(path: String, content: String) -> Result<(), String> {
    std::fs::write(&path, content).map_err(|e| format!("No se pudo guardar {path}: {e}"))
}

/// Lo único que puede llamar PoliformaT (ventana remota): informar de una entrega.
#[tauri::command]
async fn exam_report(kind: String, payload: Value) -> Result<(), String> {
    if kind != "submission" {
        return Err("no permitido".into());
    }
    report("submission", payload).await;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Navegador de examen
// ---------------------------------------------------------------------------------------------

const INJECT: &str = include_str!("inject.js");

fn inject_script(cfg: &ExamConfig) -> String {
    let settings = json!({
        "sel": cfg.browser.submission,
        "allow_clipboard": cfg.browser.allow_clipboard,
        "kiosk": cfg.browser.kiosk,
    });
    INJECT.replace("__TESTLOCK_CFG__", &settings.to_string())
}

#[tauri::command]
async fn open_exam_browser(app: AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("exam") {
        let _ = w.unminimize();
        let _ = w.set_focus();
        return Ok(());
    }
    let st = agent_call("GET", "/status", None).await?;
    remember_config(&app, &st);
    let cfg = app.state::<Arc<Shared>>().config.lock().unwrap().clone().ok_or("No hay ningún examen activo")?;
    let start: url::Url = cfg.browser.start_url.parse().map_err(|_| "URL de inicio no válida")?;
    let exam_folder = st.get("exam_folder").and_then(|v| v.as_str()).map(PathBuf::from);

    let nav_app = app.clone();
    let dl_cfg = cfg.clone();
    let builder = WebviewWindowBuilder::new(&app, "exam", WebviewUrl::External(start))
        .title(format!("{} — TestLock", cfg.title))
        // Ventana normal y maximizada: el alumno puede volver a TestLock (tiempo, entrega, terminar)
        // con Alt+Tab o la barra de tareas. La pantalla completa encima de todo dejaba la ventana
        // en negro en algunos equipos y no dejaba ver nada más.
        .inner_size(1280.0, 860.0)
        .min_inner_size(760.0, 500.0)
        .maximized(true)
        .center()
        .initialization_script(&inject_script(&cfg))
        .on_navigation(move |url| {
            let shared = nav_app.state::<Arc<Shared>>();
            let cfg = shared.config.lock().unwrap().clone();
            let href = url.to_string();
            let allowed = match (&cfg, url.scheme()) {
                (_, "about" | "data" | "blob") => true,
                (Some(c), "https" | "http") => c.url_verdict(&href).allowed(),
                _ => false,
            };
            let kind = if allowed { "url_visit" } else { "url_blocked" };
            tauri::async_runtime::spawn(async move { report(kind, json!({ "url": href, "source": "exam_browser" })).await });
            allowed
        })
        .on_download(move |_webview, event| match event {
            DownloadEvent::Requested { url, destination } => {
                if !dl_cfg.browser.allow_downloads {
                    let u = url.to_string();
                    tauri::async_runtime::spawn(async move { report("url_blocked", json!({ "url": u, "reason": "download" })).await });
                    return false;
                }
                // Lo descargado de PoliformaT va a la carpeta del examen (cuenta como permitido).
                if let (Some(folder), Some(name)) = (&exam_folder, destination.file_name().map(|n| n.to_owned())) {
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
                    tauri::async_runtime::spawn(async move {
                        report("download", json!({ "url": u, "name": name, "path": p })).await
                    });
                }
                true
            }
            _ => true,
        });
    let window = builder.build().map_err(|e| e.to_string())?;
    // Cambiar entre el navegador del examen y la ventana de TestLock no es salir del examen: solo se
    // informa cuando el foco se va a otra aplicación, y la vuelta solo si antes se informó la salida.
    let focus_app = app.clone();
    window.on_window_event(move |ev| {
        if let WindowEvent::Focused(focused) = ev {
            let f = *focused;
            let app = focus_app.clone();
            tauri::async_runtime::spawn(async move {
                let shared = app.state::<Arc<Shared>>().inner().clone();
                if f {
                    if std::mem::replace(&mut *shared.left.lock().unwrap(), false) {
                        report("focus_change", json!({ "window": "exam", "focused": true })).await;
                    }
                    return;
                }
                tokio::time::sleep(Duration::from_millis(400)).await;
                let ours = app.webview_windows().values().any(|w| w.is_focused().unwrap_or(false));
                if !ours {
                    *shared.left.lock().unwrap() = true;
                    report("focus_change", json!({ "window": "exam", "focused": false })).await;
                }
            });
        }
    });
    Ok(())
}

/// Vuelve a cargar PoliformaT desde el principio (si la página se queda en blanco o en negro).
#[tauri::command]
fn reload_exam_browser(app: AppHandle) -> Result<(), String> {
    let w = app.get_webview_window("exam").ok_or("La ventana del examen no está abierta.")?;
    let cfg = app.state::<Arc<Shared>>().config.lock().unwrap().clone().ok_or("No hay ningún examen activo")?;
    let url: url::Url = cfg.browser.start_url.parse().map_err(|_| "URL de inicio no válida")?;
    w.navigate(url).map_err(|e| e.to_string())?;
    let _ = w.unminimize();
    let _ = w.set_focus();
    Ok(())
}

#[tauri::command]
fn close_exam_browser(app: AppHandle) {
    if let Some(w) = app.get_webview_window("exam") {
        let _ = w.destroy();
    }
}

/// Vigila el número de pantallas mientras hay examen.
fn watch_displays(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(10)).await;
            let active = app.state::<Arc<Shared>>().config.lock().unwrap().is_some();
            if !active {
                continue;
            }
            let Some(main) = app.get_webview_window("main") else { continue };
            let count = main.available_monitors().map(|m| m.len()).unwrap_or(1);
            let changed = {
                let shared = app.state::<Arc<Shared>>();
                let mut last = shared.displays.lock().unwrap();
                let changed = *last != Some(count);
                *last = Some(count);
                changed
            };
            if changed {
                report("display_change", json!({ "count": count })).await;
            }
            // Escritorios virtuales: lo que pase en otro escritorio ya queda registrado (procesos,
            // red, archivos), pero se avisa al profesor de que el alumno tiene más de uno.
            if let Ok(Some(desks)) = tauri::async_runtime::spawn_blocking(count_desktops).await {
                let changed = {
                    let shared = app.state::<Arc<Shared>>();
                    let mut last = shared.desktops.lock().unwrap();
                    let changed = *last != Some(desks);
                    *last = Some(desks);
                    changed
                };
                if changed {
                    report("desktop_change", json!({ "count": desks })).await;
                }
            }
        }
    });
}

/// Ejecuta un comando sin abrir ventana y devuelve su salida estándar.
fn run_quiet(cmd: &str, args: &[&str]) -> Option<String> {
    let mut c = std::process::Command::new(cmd);
    c.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = c.output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Número de escritorios virtuales (Windows), espacios (macOS) o áreas de trabajo (Linux).
/// `None` si no se puede saber en este sistema.
fn count_desktops() -> Option<usize> {
    if cfg!(target_os = "windows") {
        // La lista de escritorios se guarda como GUID de 16 bytes seguidos (32 caracteres hex).
        // Si la clave no existe, nunca se ha creado un segundo escritorio.
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops";
        let Some(out) = run_quiet("reg", &["query", key, "/v", "VirtualDesktopIDs"]) else { return Some(1) };
        let hex = out.lines().find(|l| l.contains("VirtualDesktopIDs"))?.split_whitespace().last()?.to_string();
        Some((hex.len() / 32).max(1))
    } else if cfg!(target_os = "macos") {
        // Cada espacio aparece con su ManagedSpaceID; el «Current Space» de cada pantalla lo repite.
        let out = run_quiet("defaults", &["read", "com.apple.spaces", "SpacesDisplayConfiguration"])?;
        let ids = out.matches("ManagedSpaceID").count();
        let current = out.matches("\"Current Space\"").count();
        Some(ids.saturating_sub(current).max(1))
    } else {
        let out = run_quiet("xprop", &["-root", "_NET_NUMBER_OF_DESKTOPS"])?;
        let mut n: usize = out.rsplit('=').next()?.trim().parse().ok()?;
        // GNOME con áreas dinámicas siempre deja una vacía al final.
        let dynamic = run_quiet("gsettings", &["get", "org.gnome.mutter", "dynamic-workspaces"]).map(|s| s.trim() == "true").unwrap_or(false);
        if dynamic && n > 1 {
            n -= 1;
        }
        Some(n.max(1))
    }
}

// ---------------------------------------------------------------------------------------------
// Ventana y actualizaciones
// ---------------------------------------------------------------------------------------------

/// La ventana principal sale con la proporción de la pantalla del equipo, sin ocuparla entera.
/// Se crea oculta (tauri.conf.json) y se muestra ya con su tamaño, para que no dé un salto.
fn size_main_window(app: &tauri::App) {
    let Some(win) = app.get_webview_window("main") else { return };
    let monitor = win.current_monitor().ok().flatten().or_else(|| win.primary_monitor().ok().flatten());
    if let Some(m) = monitor {
        let screen = m.size().to_logical::<f64>(m.scale_factor());
        if screen.width > 0.0 && screen.height > 0.0 {
            let ratio = screen.height / screen.width;
            let mut width = (screen.width * 0.7).clamp(860.0, 1380.0).min(screen.width * 0.94);
            let mut height = width * ratio;
            let max_height = screen.height * 0.84;
            if height > max_height {
                height = max_height;
                width = height / ratio;
            }
            let _ = win.set_size(tauri::LogicalSize::new(width.round(), height.round()));
            let _ = win.center();
        }
    }
    let _ = win.show();
    let _ = win.set_focus();
}

const LATEST_JSON: &str = "https://github.com/testlock-es/testlock-app/releases/latest/download/latest.json";

/// Versión publicada más reciente. En Linux la app se instala como paquete (.deb/.rpm) y no se
/// puede actualizar sola: con esto se avisa al alumno de que hay una versión nueva.
#[tauri::command]
async fn latest_version() -> Result<Option<String>, String> {
    let client = reqwest::Client::builder().timeout(Duration::from_secs(15)).build().map_err(|e| e.to_string())?;
    let res = client.get(LATEST_JSON).send().await.map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Ok(None);
    }
    let v: Value = res.json().await.map_err(|e| e.to_string())?;
    Ok(v.get("version").and_then(|v| v.as_str()).map(|s| s.trim_start_matches('v').to_string()))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(Arc::new(Shared::default()))
        .setup(|app| {
            size_main_window(app);
            watch_displays(app.handle().clone());
            guard::spawn(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            agent_status,
            agent_device,
            agent_start,
            agent_inventory,
            agent_receipt,
            agent_log,
            agent_finish,
            agent_event,
            save_text_file,
            open_exam_browser,
            close_exam_browser,
            reload_exam_browser,
            exam_report,
            system_user,
            latest_version,
        ])
        .run(tauri::generate_context!())
        .expect("error al iniciar TestLock");
}
