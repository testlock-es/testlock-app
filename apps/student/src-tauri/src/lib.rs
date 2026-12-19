//! Aplicación del alumno: interfaz + navegador de examen. No tiene privilegios: todo lo que
//! bloquea o registra el sistema lo hace el servicio `testlock-agent`, al que habla por IPC local.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};
use testlock_core::config::ExamConfig;

mod browser;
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
pub(crate) struct Shared {
    config: Mutex<Option<ExamConfig>>,
    displays: Mutex<Option<usize>>,
    desktops: Mutex<Option<usize>>,
    /// El alumno ha salido del navegador del examen a otra aplicación (no a TestLock).
    left: Mutex<bool>,
    /// Pestañas del navegador del examen.
    tabs: Mutex<browser::Tabs>,
    /// Normas de prueba del navegador (botón de pruebas de la pantalla de inicio), sin examen.
    browser_test: Mutex<Option<ExamConfig>>,
}

fn remember_config(app: &AppHandle, status: &Value) {
    let cfg: Option<ExamConfig> = status.get("config").cloned().and_then(|c| serde_json::from_value(c).ok());
    *app.state::<Arc<Shared>>().config.lock().unwrap() = cfg;
    browser::recheck(app);
}

pub(crate) async fn report(kind: &str, payload: Value) {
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
    browser::close(&app);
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

pub(crate) fn inject_script(cfg: &ExamConfig) -> String {
    let settings = json!({
        "sel": cfg.browser.submission,
        "allow_clipboard": cfg.browser.allow_clipboard,
        "kiosk": cfg.browser.kiosk,
    });
    INJECT.replace("__TESTLOCK_CFG__", &settings.to_string())
}

#[tauri::command]
async fn open_exam_browser(app: AppHandle) -> Result<(), String> {
    let st = agent_call("GET", "/status", None).await?;
    remember_config(&app, &st);
    let exam_folder = st.get("exam_folder").and_then(|v| v.as_str()).map(PathBuf::from);
    browser::open(&app, exam_folder).await
}

/// Vuelve a cargar PoliformaT en la pestaña activa (si la página se queda en blanco o en negro).
#[tauri::command]
fn reload_exam_browser(app: AppHandle) -> Result<(), String> {
    browser::reload_home(&app)
}

/// SOLO PARA PRUEBAS: abre el navegador del examen sin examen, con unas normas de ejemplo.
/// Se quitará (con su botón) antes de la versión definitiva.
#[tauri::command]
async fn open_test_browser(app: AppHandle) -> Result<(), String> {
    browser::open_test(&app).await
}

#[tauri::command]
fn close_exam_browser(app: AppHandle) {
    browser::close(&app);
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
/// Se crea oculta (tauri.conf.json) y la muestra la interfaz (`app_ready`) cuando ya tiene pintada la
/// primera pantalla con sus fuentes: así no se ve el blanco inicial ni la carga a trozos. Por si la
/// interfaz fallara, se muestra igualmente a los 4 s.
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
    let late = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(4)).await;
        show_main(&late);
    });
}

fn show_main(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        if !win.is_visible().unwrap_or(true) {
            let _ = win.show();
            let _ = win.set_focus();
        }
    }
}

/// La interfaz ya ha pintado su primera pantalla: se enseña la ventana.
#[tauri::command]
fn app_ready(app: AppHandle) {
    show_main(&app);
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
            browser::browser_state,
            browser::browser_select,
            browser::browser_close_tab,
            browser::browser_new_tab,
            browser::browser_go,
            browser::browser_action,
            browser::browser_reveal,
            open_test_browser,
            app_ready,
            browser::browser_background,
            browser::browser_ready,
            latest_version,
        ])
        .run(tauri::generate_context!())
        .expect("error al iniciar TestLock");
}
