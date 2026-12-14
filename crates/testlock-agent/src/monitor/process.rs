//! Apertura y cierre de aplicaciones (sondeo cada segundo con sysinfo, igual en los tres SO).
//! Las apps prohibidas se cierran si la configuración lo indica.

use std::collections::HashMap;
use std::path::Path;

use serde_json::json;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System, UpdateKind, Users};
use testlock_core::config::{ExamConfig, Platform};

pub struct ProcessEvent {
    pub kind: &'static str,
    pub payload: serde_json::Value,
}

#[derive(Clone)]
struct Known {
    name: String,
    path: Option<String>,
    user_app: bool,
}

pub struct ProcessMonitor {
    sys: System,
    users: Users,
    known: HashMap<Pid, Known>,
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

impl ProcessMonitor {
    pub fn new(student_user: Option<String>) -> Self {
        let sys = System::new_with_specifics(RefreshKind::nothing());
        Self {
            sys,
            users: Users::new_with_refreshed_list(),
            known: HashMap::new(),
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
            let path = p.exe().map(|e| e.to_string_lossy().to_string());
            let owner = p.user_id().and_then(|u| self.users.get_user_by_id(u)).map(|u| u.name().to_string());
            let by_student = match (&self.student_user, &owner) {
                (Some(s), Some(o)) => o.eq_ignore_ascii_case(s) || o.to_ascii_lowercase().ends_with(&format!("\\{}", s.to_ascii_lowercase())),
                (None, _) => true,
                _ => false,
            };
            let user_app = by_student && !path.as_deref().map(is_system_path).unwrap_or(false);
            let k = Known { name: name.clone(), path: path.clone(), user_app };
            seen.insert(*pid, k.clone());

            if self.known.contains_key(pid) {
                continue;
            }
            let forbidden = cfg.forbidden_app(&name, self.platform).cloned();
            let mut killed = false;
            if let Some(f) = &forbidden {
                if cfg.apps.kill_forbidden {
                    killed = p.kill();
                }
                tracing::warn!("app prohibida: {} ({:?}) cerrada={killed}", name, f.kind);
            }
            // Al empezar solo informamos de apps del alumno o prohibidas (no de cientos de procesos del sistema).
            if !self.first || user_app || forbidden.is_some() {
                if user_app || forbidden.is_some() {
                    out.push(ProcessEvent {
                        kind: "process_start",
                        payload: json!({
                            "name": name,
                            "pid": pid.as_u32(),
                            "path": path,
                            "user_app": user_app,
                            "initial": self.first,
                            "forbidden": forbidden.as_ref().map(|f| f.kind),
                            "killed": if forbidden.is_some() { Some(killed) } else { None },
                        }),
                    });
                    if killed {
                        out.push(ProcessEvent { kind: "process_killed", payload: json!({ "name": name, "pid": pid.as_u32() }) });
                    }
                }
            }
        }

        for (pid, k) in &self.known {
            if !seen.contains_key(pid) && k.user_app {
                out.push(ProcessEvent {
                    kind: "process_end",
                    payload: json!({ "name": k.name, "pid": pid.as_u32(), "path": k.path }),
                });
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
    fn detects_new_process() {
        let cfg: ExamConfig =
            serde_json::from_str(include_str!("../../../testlock-core/tests/fixtures/config_paper.json")).unwrap();
        let mut m = ProcessMonitor::new(None);
        m.poll(&cfg);
        // Proceso de usuario igual en los tres sistemas: este mismo binario de pruebas, ejecutando
        // solo la prueba auxiliar que espera. (Un «sleep» del sistema no sirve: en Windows no existe
        // o está en una ruta de sistema, y esas no se notifican.)
        let exe = std::env::current_exe().unwrap();
        let mut child = std::process::Command::new(exe)
            .args(["--ignored", "--exact", "monitor::process::tests::helper_wait", "--quiet"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        std::thread::sleep(std::time::Duration::from_millis(500));
        let ev = m.poll(&cfg);
        assert!(ev.iter().any(|e| e.kind == "process_start" && e.payload["pid"] == pid), "debe ver el proceso nuevo");
        child.kill().unwrap();
        child.wait().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let ev = m.poll(&cfg);
        assert!(ev.iter().any(|e| e.kind == "process_end" && e.payload["pid"] == pid), "debe ver el cierre");
    }

    /// Auxiliar de `detects_new_process`: solo se ejecuta cuando esa prueba la lanza.
    #[test]
    #[ignore]
    fn helper_wait() {
        std::thread::sleep(std::time::Duration::from_secs(10));
    }
}
