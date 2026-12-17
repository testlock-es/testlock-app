//! Vigilante de ventanas (de momento, Windows). Corre en la sesión del alumno, sin privilegios,
//! porque el agente es un servicio y no ve las ventanas del escritorio.
//!
//! - Al empezar el examen reinicia los navegadores que estuvieran abiertos y recupera sus pestañas:
//!   al recargarse pasan por el filtro de red, así que solo cargan las webs permitidas (lo que
//!   hubiera en caché deja de verse).
//! - Con «Solo permitidas», cierra las ventanas de los programas que no están en la lista (y, si el
//!   programa sigue abierto unos segundos después, lo termina). Los navegadores no se cierran.
//!
//! Nada de esto avisa al profesor: TestLock lo ha impedido y queda en el registro del alumno.

use tauri::AppHandle;

#[cfg(windows)]
pub fn spawn(app: AppHandle) {
    std::thread::spawn(move || imp::run(app));
}

#[cfg(not(windows))]
pub fn spawn(_app: AppHandle) {}

#[cfg(windows)]
mod imp {
    use std::collections::{HashMap, HashSet};
    use std::sync::Arc;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    use serde_json::json;
    use tauri::{AppHandle, Emitter, Manager};
    use testlock_core::config::{app_stem, AppsMode, ExamConfig};

    use crate::Shared;

    const BROWSERS: &[&str] = &[
        "chrome", "msedge", "brave", "opera", "vivaldi", "firefox", "chromium", "arc", "yandex", "librewolf", "waterfox",
        "zen", "thorium",
    ];
    /// Los de Firefox recuperan las pestañas solos al reabrirse; los demás, con este argumento.
    const GECKO: &[&str] = &["firefox", "librewolf", "waterfox", "zen"];
    /// Tiempo que se da a un programa para cerrarse antes de terminarlo.
    const GRACE: Duration = Duration::from_secs(3);

    fn is_browser(stem: &str) -> bool {
        BROWSERS.contains(&stem)
    }

    /// Ventanas que nunca se cierran: el propio sistema, TestLock y diálogos del sistema.
    fn always_ok(stem: &str, path: &str) -> bool {
        const EXACT: &[&str] = &[
            "explorer", "applicationframehost", "systemsettings", "taskmgr", "textinputhost", "shellexperiencehost",
            "startmenuexperiencehost", "searchhost", "searchapp", "lockapp", "msedgewebview2", "dwm", "sihost",
            "ctfmon", "widgets", "widgetboard", "securityhealthsystray", "rundll32", "consent", "credentialuibroker",
            "pickerhost", "openwith", "snippingtool", "screenclippinghost", "shellhost",
        ];
        const PARTS: &[&str] = &["update", "helper", "overlay", "tray", "notifier", "crash", "installer", "setup", "uninst"];
        if stem.starts_with("testlock") || EXACT.contains(&stem) || PARTS.iter().any(|p| stem.contains(p)) {
            return true;
        }
        let p = path.to_ascii_lowercase().replace('/', "\\");
        p.starts_with("c:\\windows\\") && !["notepad", "mspaint", "write", "wordpad"].contains(&stem)
    }

    #[derive(Default)]
    struct State {
        exam: Option<String>,
        reloaded: bool,
        closing: HashMap<u32, Instant>,
        reported: HashSet<String>,
    }

    pub fn run(app: AppHandle) {
        let mut st = State::default();
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let cfg = app.state::<Arc<Shared>>().config.lock().unwrap().clone();
            let Some(cfg) = cfg else {
                st = State::default();
                continue;
            };
            if st.exam.as_deref() != Some(cfg.exam_id.as_str()) {
                st = State { exam: Some(cfg.exam_id.clone()), ..Default::default() };
            }
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
            if now < cfg.starts_at.timestamp() {
                continue;
            }
            tick(&app, &cfg, &mut st);
        }
    }

    struct Proc {
        stem: String,
        name: String,
        path: String,
        windows: Vec<isize>,
    }

    fn tick(app: &AppHandle, cfg: &ExamConfig, st: &mut State) {
        let own = std::process::id();
        let mut procs: HashMap<u32, Proc> = HashMap::new();
        for (hwnd, pid) in win::windows() {
            if pid == own {
                continue;
            }
            if let Some(p) = procs.get_mut(&pid) {
                p.windows.push(hwnd);
                continue;
            }
            let Some(path) = win::exe_path(pid) else { continue };
            let name = path.rsplit(['\\', '/']).next().unwrap_or(&path).to_string();
            procs.insert(pid, Proc { stem: app_stem(&name), name, path, windows: vec![hwnd] });
        }

        // 1) Una vez por examen: reiniciar los navegadores abiertos.
        if !st.reloaded {
            st.reloaded = true;
            let mut open: HashMap<String, String> = HashMap::new();
            for p in procs.values().filter(|p| is_browser(&p.stem)) {
                open.entry(p.stem.clone()).or_insert_with(|| p.path.clone());
            }
            for (stem, path) in open {
                restart_browser(&stem, &path);
                tracing_report(app, "browser_reloaded", json!({ "name": stem }));
                let _ = app.emit("guard-notice", format!("Hemos reiniciado {}: ahora solo carga las webs permitidas.", nice(&stem)));
            }
        }

        // 2) «Solo permitidas»: cerrar las ventanas de lo que no está en la lista.
        if cfg.apps.mode == AppsMode::Allowlist {
            for (pid, p) in &procs {
                if is_browser(&p.stem) || always_ok(&p.stem, &p.path) || cfg.app_allowed(&p.name) || st.closing.contains_key(pid) {
                    continue;
                }
                for h in &p.windows {
                    win::close_window(*h);
                }
                st.closing.insert(*pid, Instant::now());
                if st.reported.insert(p.stem.clone()) {
                    tracing_report(app, "app_closed", json!({ "name": p.name, "path": p.path, "reason": "not_allowed" }));
                    let _ = app.emit("guard-notice", format!("Hemos cerrado {}: no está permitido en este examen.", p.name.trim_end_matches(".exe").trim_end_matches(".EXE")));
                }
            }
        }

        // Lo que no se ha cerrado por las buenas se termina; lo que ya no existe se olvida.
        if !st.closing.is_empty() {
            let alive: HashSet<u32> = win::processes().into_iter().map(|(pid, _)| pid).collect();
            st.closing.retain(|pid, since| {
                if !alive.contains(pid) {
                    return false;
                }
                if since.elapsed() >= GRACE {
                    win::terminate(*pid);
                    return false;
                }
                true
            });
        }
    }

    /// Termina el navegador entero y lo vuelve a abrir con las mismas pestañas.
    fn restart_browser(stem: &str, path: &str) {
        for (pid, name) in win::processes() {
            if app_stem(&name) == stem {
                win::terminate(pid);
            }
        }
        std::thread::sleep(Duration::from_millis(1500));
        let mut cmd = std::process::Command::new(path);
        if !GECKO.contains(&stem) {
            cmd.arg("--restore-last-session");
        }
        let _ = cmd.spawn();
    }

    fn nice(stem: &str) -> &str {
        match stem {
            "chrome" => "Chrome",
            "msedge" => "Edge",
            "firefox" => "Firefox",
            "opera" => "Opera",
            "brave" => "Brave",
            "vivaldi" => "Vivaldi",
            other => other,
        }
    }

    fn tracing_report(_app: &AppHandle, kind: &'static str, payload: serde_json::Value) {
        tauri::async_runtime::spawn(async move { crate::report(kind, payload).await });
    }

    mod win {
        use windows::core::PWSTR;
        use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, TRUE, WPARAM};
        use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
        use windows::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
        };
        use windows::Win32::System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, TerminateProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            PROCESS_TERMINATE,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetWindow, GetWindowLongW, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible, PostMessageW,
            GWL_EXSTYLE, GW_OWNER, WM_CLOSE, WS_EX_TOOLWINDOW,
        };

        unsafe extern "system" fn collect(hwnd: HWND, lp: LPARAM) -> BOOL {
            let out = &mut *(lp.0 as *mut Vec<(isize, u32)>);
            if !IsWindowVisible(hwnd).as_bool() || GetWindowTextLengthW(hwnd) == 0 {
                return TRUE;
            }
            let owned = GetWindow(hwnd, GW_OWNER).map(|h| !h.0.is_null()).unwrap_or(false);
            let tool = (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32) & WS_EX_TOOLWINDOW.0 != 0;
            if owned || tool {
                return TRUE;
            }
            let mut cloaked: u32 = 0;
            let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4);
            if cloaked != 0 {
                return TRUE;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid != 0 {
                out.push((hwnd.0 as isize, pid));
            }
            TRUE
        }

        /// Ventanas de aplicación visibles: (ventana, proceso).
        pub fn windows() -> Vec<(isize, u32)> {
            let mut v: Vec<(isize, u32)> = Vec::new();
            unsafe {
                let _ = EnumWindows(Some(collect), LPARAM(&mut v as *mut _ as isize));
            }
            v
        }

        pub fn exe_path(pid: u32) -> Option<String> {
            unsafe {
                let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
                let mut buf = [0u16; 1024];
                let mut len = buf.len() as u32;
                let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
                let _ = CloseHandle(h);
                r.ok()?;
                Some(String::from_utf16_lossy(&buf[..len as usize]))
            }
        }

        pub fn close_window(hwnd: isize) {
            unsafe {
                let _ = PostMessageW(HWND(hwnd as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }

        pub fn terminate(pid: u32) -> bool {
            unsafe {
                match OpenProcess(PROCESS_TERMINATE, false, pid) {
                    Ok(h) => {
                        let ok = TerminateProcess(h, 1).is_ok();
                        let _ = CloseHandle(h);
                        ok
                    }
                    Err(_) => false,
                }
            }
        }

        /// Todos los procesos: (pid, nombre del ejecutable).
        pub fn processes() -> Vec<(u32, String)> {
            let mut out = Vec::new();
            unsafe {
                let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
                let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
                if Process32FirstW(snap, &mut e).is_ok() {
                    loop {
                        let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                        out.push((e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..n])));
                        if Process32NextW(snap, &mut e).is_err() {
                            break;
                        }
                    }
                }
                let _ = CloseHandle(snap);
            }
            out
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Solo enumera y clasifica (no cierra nada): `cargo test guard -- --nocapture --ignored`.
        #[test]
        #[ignore]
        fn list_windows() {
            let cfg: ExamConfig = serde_json::from_str(include_str!("../../../../crates/testlock-core/tests/fixtures/config_poliformat.json")).unwrap();
            let mut seen = HashSet::new();
            for (_, pid) in win::windows() {
                if !seen.insert(pid) {
                    continue;
                }
                let Some(path) = win::exe_path(pid) else { continue };
                let name = path.rsplit('\\').next().unwrap().to_string();
                let stem = app_stem(&name);
                let what = if is_browser(&stem) {
                    "NAVEGADOR (se reinicia)"
                } else if always_ok(&stem, &path) {
                    "sistema"
                } else if cfg.app_allowed(&name) {
                    "permitido"
                } else {
                    "SE CERRARÍA"
                };
                println!("{what:24} {name}  ({path})");
            }
        }
    }
}
