//! Apertura y cierre de aplicaciones (sondeo cada segundo con sysinfo, igual en los tres SO).
//! Las apps prohibidas se cierran si la configuración lo indica.
//!
//! Se informa por programa, no por proceso: un navegador abre decenas de procesos y eso no son
//! decenas de aperturas. Un programa prohibido que el sistema vuelve a lanzar (una app de bandeja
//! que lo relanza) se cierra cada vez, pero solo se informa la primera y luego un resumen.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::json;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System, UpdateKind, Users};
use testlock_core::config::{app_stem, ExamConfig, Platform};

pub struct ProcessEvent {
    pub kind: &'static str,
    pub payload: serde_json::Value,
}

#[derive(Clone)]
struct Known {
    stem: String,
    user_app: bool,
}

/// Cierres repetidos de un mismo programa prohibido, pendientes de resumir.
struct Kills {
    name: String,
    pending: u32,
    last_report: Instant,
}

/// Cada cuánto se resume un programa prohibido que vuelve a abrirse.
const KILL_SUMMARY_EVERY: Duration = Duration::from_secs(120);

pub struct ProcessMonitor {
    sys: System,
    users: Users,
    known: HashMap<Pid, Known>,
    /// Programas del alumno de los que ya se informó la apertura (por nombre).
    open_apps: HashSet<String>,
    kills: HashMap<String, Kills>,
    /// Procesos prohibidos ya contados (para no contar los reintentos de cierre).
    tried: HashSet<Pid>,
    student_user: Option<String>,
    first: bool,
    platform: Platform,
}

/// Carpetas del sistema cuyos procesos no son "apps del alumno".
fn is_system_path(p: &str) -> bool {
    let l = p.to_ascii_lowercase().replace('\\', "/");
    ["c:/windows/", "/system/", "/usr/libexec/", "/usr/lib/", "/usr/sbin/", "/sbin/", "/lib/systemd/", "/library/apple/"]
        .iter()
        .any(|s| l.starts_with(s))
}

/// Procesos auxiliares que no son una aplicación que el alumno use: actualizadores, servicios de
/// sincronización, utilidades de la tarjeta gráfica, ayudantes de navegadores… Avisar de ellos solo
/// asusta y no dice nada del examen. (Las apps prohibidas se comprueban antes que esto.)
fn is_background(stem: &str) -> bool {
    const EXACT: &[&str] = &[
        "msedgewebview2", "crashpad_handler", "backgroundtaskhost", "runtimebroker", "widgetservice", "widgetboard",
        "nvcontainer", "nvidia overlay", "nvidia share", "nvidia web helper", "amdrsserv", "amdrssrcext", "cncmd",
        "radeonsoftware", "asus_framework", "googledrivefs", "filecoauth", "jusched", "translucenttb", "ccxprocess",
        "opushutil", "nierserver", "actionsserver", "xboxservice", "gamebar", "gamebarftserver", "phoneexperiencehost",
        "crossdeviceservice", "crossdeviceresume", "searchhost", "startmenuexperiencehost", "textinputhost",
        "shellexperiencehost", "lockapp", "securityhealthsystray", "ctfmon", "dllhost", "conhost", "sihost",
        "taskhostw", "explorer", "applicationframehost", "systemsettings", "useroobebroker", "smartscreen",
        "cmediaaudiocontrolpanel", "realtekaudioservice", "rtkauduservice64", "igfxem", "onedrive",
        "mdworker", "mds_stores", "cfprefsd", "distnoted", "trustd", "secd", "corespotlightd", "finder", "dock",
        "systemuiserver", "controlcenter", "notificationcenter", "gnome-shell", "plasmashell", "xdg-desktop-portal",
        "pipewire", "wireplumber", "pulseaudio", "ibus-daemon", "gsd-xsettings", "tracker-miner-fs-3",
    ];
    const PARTS: &[&str] = &[
        "update", "helper", "crashpad", "crashreport", "crash_report", "broker", "service", "svc", "sync",
        "tray", "daemon", "agent", "launcher", "notifier", "telemetry", "collab", "ipc", "host", "overlay",
    ];
    stem.starts_with("testlock") || EXACT.contains(&stem) || PARTS.iter().any(|p| stem.contains(p))
}

impl ProcessMonitor {
    pub fn new(student_user: Option<String>) -> Self {
        let sys = System::new_with_specifics(RefreshKind::nothing());
        Self {
            sys,
            users: Users::new_with_refreshed_list(),
            known: HashMap::new(),
            open_apps: HashSet::new(),
            kills: HashMap::new(),
            tried: HashSet::new(),
            student_user,
            first: true,
            platform: Platform::current(),
        }
    }

    fn refresh(&mut self) {
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet).with_user(UpdateKind::OnlyIfNotSet),
        );
    }

    /// Compara con la lista anterior y devuelve aperturas/cierres. Cierra las apps prohibidas.
    pub fn poll(&mut self, cfg: &ExamConfig) -> Vec<ProcessEvent> {
        self.refresh();
        let mut out = Vec::new();
        let mut seen = HashMap::new();
        let own_pid = sysinfo::get_current_pid().ok();

        for (pid, p) in self.sys.processes() {
            if Some(*pid) == own_pid || p.thread_kind().is_some() {
                continue;
            }
            let name = p.name().to_string_lossy().to_string();
            let stem = app_stem(&name);
            let path = p.exe().map(|e| e.to_string_lossy().to_string());
            let owner = p.user_id().and_then(|u| self.users.get_user_by_id(u)).map(|u| u.name().to_string());
            let by_student = match (&self.student_user, &owner) {
                (Some(s), Some(o)) => o.eq_ignore_ascii_case(s) || o.to_ascii_lowercase().ends_with(&format!("\\{}", s.to_ascii_lowercase())),
                (None, _) => true,
                _ => false,
            };
            let user_app = by_student && !path.as_deref().map(is_system_path).unwrap_or(false);

            let is_new = !self.known.contains_key(pid);
            let forbidden = if is_new { cfg.forbidden_app(&name, self.platform).cloned() } else { None };

            if let Some(f) = &forbidden {
                // Si hay que cerrarlo, no se guarda en `seen`: si sobrevive, se reintenta en el siguiente sondeo.
                let killed = cfg.apps.kill_forbidden && p.kill();
                if !cfg.apps.kill_forbidden {
                    seen.insert(*pid, Known { stem: stem.clone(), user_app: false });
                }
                let first_try = self.tried.insert(*pid);
                match self.kills.get_mut(&stem) {
                    // Ya se avisó de este programa: se cierra en silencio y se resume cada poco.
                    Some(k) => {
                        if first_try {
                            k.pending += 1;
                        }
                    }
                    None => {
                        tracing::warn!("app prohibida: {} ({:?}) cerrada={killed}", name, f.kind);
                        out.push(ProcessEvent {
                            kind: "process_start",
                            payload: json!({
                                "name": name,
                                "pid": pid.as_u32(),
                                "path": path,
                                "user_app": user_app,
                                "initial": self.first,
                                "forbidden": f.kind,
                                "killed": killed,
                            }),
                        });
                        if killed {
                            out.push(ProcessEvent { kind: "process_killed", payload: json!({ "name": name, "pid": pid.as_u32() }) });
                        }
                        self.kills.insert(stem.clone(), Kills { name: name.clone(), pending: 0, last_report: Instant::now() });
                    }
                }
                continue;
            }

            let reportable = user_app && !is_background(&stem);
            seen.insert(*pid, Known { stem: stem.clone(), user_app: reportable });
            if is_new && reportable && self.open_apps.insert(stem.clone()) {
                out.push(ProcessEvent {
                    kind: "process_start",
                    payload: json!({
                        "name": name,
                        "pid": pid.as_u32(),
                        "path": path,
                        "user_app": true,
                        "initial": self.first,
                        "forbidden": null,
                        "killed": null,
                    }),
                });
            }
        }

        // Un programa se da por cerrado cuando no queda ningún proceso suyo.
        let still_open: HashSet<&str> = seen.values().filter(|k| k.user_app).map(|k| k.stem.as_str()).collect();
        let closed: Vec<String> = self.open_apps.iter().filter(|s| !still_open.contains(s.as_str())).cloned().collect();
        for stem in closed {
            self.open_apps.remove(&stem);
            out.push(ProcessEvent { kind: "process_end", payload: json!({ "name": stem }) });
        }

        // Resumen de programas prohibidos que se han vuelto a abrir y se han cerrado otra vez.
        for k in self.kills.values_mut() {
            if k.pending > 0 && k.last_report.elapsed() >= KILL_SUMMARY_EVERY {
                out.push(ProcessEvent {
                    kind: "process_killed",
                    payload: json!({ "name": k.name, "repeat": k.pending }),
                });
                k.pending = 0;
                k.last_report = Instant::now();
            }
        }

        self.known = seen;
        self.first = false;
        out
    }
}

/// Nombre de archivo de una ruta (para mostrar).
#[allow(dead_code)]
pub fn file_name(p: &str) -> String {
    Path::new(p).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_paths() {
        assert!(is_system_path(r"C:\Windows\System32\svchost.exe"));
        assert!(is_system_path("/usr/lib/systemd/systemd"));
        assert!(!is_system_path(r"C:\Program Files\Microsoft Office\root\Office16\WINWORD.EXE"));
        assert!(!is_system_path("/Applications/Safari.app/Contents/MacOS/Safari"));
    }

    #[test]
    fn background_helpers() {
        for s in ["msedgewebview2", "googleupdate", "adobecollabsync", "onedrive.sync.service", "copilotapphost", "testlock-student"] {
            assert!(is_background(s), "{s} es un proceso auxiliar");
        }
        for s in ["opera", "winword", "code", "firefox", "chrome", "discord"] {
            assert!(!is_background(s), "{s} es una aplicación del alumno");
        }
    }

    #[test]
    fn detects_new_process() {
        let cfg: ExamConfig =
            serde_json::from_str(include_str!("../../../testlock-core/tests/fixtures/config_paper.json")).unwrap();
        let mut m = ProcessMonitor::new(None);
        m.poll(&cfg);
        // Proceso de usuario igual en los tres sistemas: una copia de este mismo binario de pruebas,
        // con un nombre propio (si no, el programa ya estaría "abierto" y no se informaría otra vez).
        let src = std::env::current_exe().unwrap();
        let dir = std::env::temp_dir().join(format!("tl-proc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join(if cfg!(windows) { "examenprueba.exe" } else { "examenprueba" });
        std::fs::copy(&src, &exe).unwrap();
        let mut child = std::process::Command::new(&exe)
            .args(["--ignored", "--exact", "monitor::process::tests::helper_wait", "--quiet"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
        let ev = m.poll(&cfg);
        assert!(ev.iter().any(|e| e.kind == "process_start" && e.payload["name"].as_str().unwrap_or("").starts_with("examenprueba")), "debe ver el programa nuevo");
        child.kill().unwrap();
        child.wait().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let ev = m.poll(&cfg);
        assert!(ev.iter().any(|e| e.kind == "process_end" && e.payload["name"] == "examenprueba"), "debe ver el cierre");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Auxiliar de `detects_new_process`: solo se ejecuta cuando esa prueba la lanza.
    #[test]
    #[ignore]
    fn helper_wait() {
        std::thread::sleep(std::time::Duration::from_secs(10));
    }
}
