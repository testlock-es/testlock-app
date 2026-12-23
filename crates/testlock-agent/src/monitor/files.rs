//! Archivos abiertos por el alumno.
//!
//! - Linux: recorre /proc/<pid>/fd de los procesos del alumno.
//! - macOS: `lsof` del usuario (sin entitlements). Con Endpoint Security se podrá bloquear la apertura.
//! - Windows: carpeta "Recientes" del alumno, que Windows actualiza al abrir un archivo desde el
//!   Explorador o desde una aplicación (registra "abrió el archivo X").
//!
//! Inventario: los archivos que el alumno pone en la carpeta del examen antes de empezar
//! (apuntes, chuletas permitidas) se registran con su hash; lo que se abra fuera de ahí se marca.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::json;
use sha2::{Digest, Sha256};

pub const MAX_HASH_BYTES: u64 = 200 * 1024 * 1024;

pub fn sha256_file(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_HASH_BYTES {
        return None;
    }
    let mut f = std::fs::File::open(path).ok()?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(hex::encode(h.finalize()))
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct InventoryItem {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub sha256: Option<String>,
}

/// Lista (recursiva, hasta 500 archivos) la carpeta del examen.
pub fn inventory(folder: &Path) -> Vec<InventoryItem> {
    let mut out = Vec::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if let Ok(m) = e.metadata() {
                out.push(InventoryItem {
                    name: e.file_name().to_string_lossy().to_string(),
                    path: p.to_string_lossy().to_string(),
                    size: m.len(),
                    sha256: sha256_file(&p),
                });
                if out.len() >= 500 {
                    return out;
                }
            }
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

pub struct FileMonitor {
    home: PathBuf,
    exam_folder: PathBuf,
    #[cfg_attr(windows, allow(dead_code))]
    student_user: Option<String>,
    /// Hash -> nombre de los archivos del inventario.
    inventory_hashes: HashSet<String>,
    inventory_names: HashSet<String>,
    /// Nombres de archivos descargados desde PoliformaT durante el examen (los informa la interfaz).
    pub downloads: HashSet<String>,
    reported: HashSet<String>,
    #[allow(dead_code)]
    recent_seen: HashMap<String, SystemTime>,
    #[allow(dead_code)]
    started: SystemTime,
}

impl FileMonitor {
    pub fn new(home: PathBuf, exam_folder_name: &str, student_user: Option<String>) -> Self {
        let exam_folder = home.join(exam_folder_name);
        Self {
            home,
            exam_folder,
            student_user,
            inventory_hashes: HashSet::new(),
            inventory_names: HashSet::new(),
            downloads: HashSet::new(),
            reported: HashSet::new(),
            recent_seen: HashMap::new(),
            started: SystemTime::now(),
        }
    }

    pub fn exam_folder(&self) -> &Path {
        &self.exam_folder
    }

    pub fn set_inventory(&mut self, items: &[InventoryItem]) {
        self.inventory_hashes = items.iter().filter_map(|i| i.sha256.clone()).collect();
        self.inventory_names = items.iter().map(|i| i.name.to_ascii_lowercase()).collect();
    }

    /// ¿Ruta "interesante"? Documentos del alumno, no configuración interna de apps.
    #[cfg_attr(windows, allow(dead_code))]
    fn interesting(&self, p: &str) -> bool {
        let norm = p.replace('\\', "/");
        let home = self.home.to_string_lossy().replace('\\', "/");
        let in_home = norm.starts_with(&home);
        let removable = norm.starts_with("/media/") || norm.starts_with("/run/media/") || norm.starts_with("/Volumes/");
        if !(in_home || removable) {
            return false;
        }
        let rel = norm.strip_prefix(&home).unwrap_or(&norm);
        // Ocultos (.config, .cache...), Library de macOS y AppData de Windows: ruido de las apps.
        !(rel.split('/').any(|c| c.starts_with('.')) || rel.starts_with("/Library/") || rel.contains("/AppData/"))
    }

    fn event_for(&mut self, path: &str, process: Option<&str>) -> Option<serde_json::Value> {
        if !self.reported.insert(path.to_string()) {
            return None;
        }
        let p = Path::new(path);
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let in_exam_folder = path.replace('\\', "/").starts_with(&self.exam_folder.to_string_lossy().replace('\\', "/"));
        let sha = if in_exam_folder { None } else { sha256_file(p) };
        let inventory_match = sha.as_ref().map(|h| self.inventory_hashes.contains(h)).unwrap_or(false)
            || (sha.is_none() && self.inventory_names.contains(&name.to_ascii_lowercase()));
        let downloaded = self.downloads.contains(&name.to_ascii_lowercase());
        Some(json!({
            "path": path,
            "name": name,
            "process": process,
            "in_exam_folder": in_exam_folder,
            "inventory_match": inventory_match,
            "downloaded_in_exam": downloaded,
            "sha256": sha,
        }))
    }

    pub fn poll(&mut self) -> Vec<serde_json::Value> {
        let found = self.scan();
        found.into_iter().filter_map(|(path, proc_name)| self.event_for(&path, proc_name.as_deref())).collect()
    }

    #[cfg(target_os = "linux")]
    fn scan(&mut self) -> Vec<(String, Option<String>)> {
        use std::os::unix::fs::MetadataExt;
        let uid = self
            .student_user
            .as_ref()
            .and_then(|u| sysinfo::Users::new_with_refreshed_list().iter().find(|x| x.name() == u).map(|x| **x.id()));
        let mut out = Vec::new();
        let Ok(procs) = std::fs::read_dir("/proc") else { return out };
        for pe in procs.flatten() {
            let pid = pe.file_name().to_string_lossy().to_string();
            if !pid.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            if let Some(uid) = uid {
                if pe.metadata().map(|m| m.uid()).ok() != Some(uid) {
                    continue;
                }
            }
            let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok().map(|s| s.trim().to_string());
            let Ok(fds) = std::fs::read_dir(format!("/proc/{pid}/fd")) else { continue };
            for fd in fds.flatten() {
                if let Ok(target) = std::fs::read_link(fd.path()) {
                    let t = target.to_string_lossy().to_string();
                    if t.starts_with('/') && self.interesting(&t) && Path::new(&t).is_file() {
                        out.push((t, comm.clone()));
                    }
                }
            }
        }
        out
    }

    #[cfg(target_os = "macos")]
    fn scan(&mut self) -> Vec<(String, Option<String>)> {
        let Some(user) = self.student_user.clone() else { return vec![] };
        // -b: sin llamadas que puedan quedarse colgadas (discos de red, iCloud…); y nunca más de 5 s.
        let Ok(text) = crate::firewall::run_timeout(
            "lsof",
            &["-b", "-nP", "-w", "-u", &user, "-Fcn", "-a", "-d", "^txt,^mem,^cwd,^rtd"],
            std::time::Duration::from_secs(5),
        ) else {
            return vec![];
        };
        let mut out = Vec::new();
        let mut cmd: Option<String> = None;
        for line in text.lines() {
            if let Some(c) = line.strip_prefix('c') {
                cmd = Some(c.to_string());
            } else if let Some(n) = line.strip_prefix('n') {
                if n.starts_with('/') && self.interesting(n) && Path::new(n).is_file() {
                    out.push((n.to_string(), cmd.clone()));
                }
            }
        }
        out
    }

    #[cfg(target_os = "windows")]
    fn scan(&mut self) -> Vec<(String, Option<String>)> {
        // %APPDATA%\Microsoft\Windows\Recent\<archivo>.lnk
        let recent = self.home.join(r"AppData\Roaming\Microsoft\Windows\Recent");
        let mut out = Vec::new();
        let Ok(rd) = std::fs::read_dir(&recent) else { return out };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let Some(target_name) = name.strip_suffix(".lnk") else { continue };
            let Ok(modified) = e.metadata().and_then(|m| m.modified()) else { continue };
            if modified < self.started {
                continue;
            }
            let prev = self.recent_seen.insert(name.clone(), modified);
            if prev == Some(modified) {
                continue;
            }
            // Las carpetas también generan .lnk; sin extensión probablemente es carpeta.
            if !target_name.contains('.') {
                continue;
            }
            // Permitimos volver a informar si se vuelve a abrir (cambia la fecha del .lnk).
            let key = format!("{}#{}", target_name, modified.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0));
            out.push((key, Some("explorer".into())));
        }
        out.into_iter()
            .map(|(key, p)| {
                let name = key.split('#').next().unwrap_or(&key).to_string();
                let path = self.resolve_windows_name(&name);
                (path, p)
            })
            .collect()
    }

    #[cfg(target_os = "windows")]
    fn resolve_windows_name(&self, name: &str) -> String {
        // El .lnk solo da el nombre; si está en la carpeta del examen devolvemos la ruta completa.
        let candidate = self.exam_folder.join(name);
        if candidate.exists() {
            candidate.to_string_lossy().to_string()
        } else {
            // Ruta desconocida (Windows solo guarda el acceso directo): basta el nombre para cruzarlo.
            name.to_string()
        }
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    fn scan(&mut self) -> Vec<(String, Option<String>)> {
        vec![]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_and_events() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().to_path_buf();
        let exam = home.join("TestLock Examen");
        std::fs::create_dir_all(&exam).unwrap();
        std::fs::write(exam.join("resumen.pdf"), b"apuntes").unwrap();
        std::fs::write(home.join("copia.pdf"), b"apuntes").unwrap();
        std::fs::write(home.join("otro.pdf"), b"otra cosa").unwrap();
        let mut m = FileMonitor::new(home.clone(), "TestLock Examen", None);
        let inv = inventory(&exam);
        assert_eq!(inv.len(), 1);
        m.set_inventory(&inv);

        let a = m.event_for(&exam.join("resumen.pdf").to_string_lossy(), Some("evince")).unwrap();
        assert_eq!(a["in_exam_folder"], true);
        // Mismo contenido fuera de la carpeta: coincide con el inventario por hash
        let b = m.event_for(&home.join("copia.pdf").to_string_lossy(), None).unwrap();
        assert_eq!(b["inventory_match"], true);
        let c = m.event_for(&home.join("otro.pdf").to_string_lossy(), None).unwrap();
        assert_eq!(c["inventory_match"], false);
        assert!(m.event_for(&home.join("otro.pdf").to_string_lossy(), None).is_none(), "no repite");
        assert!(m.interesting(&home.join("doc.pdf").to_string_lossy()));
        assert!(!m.interesting(&home.join(".cache/x").to_string_lossy()));
        assert!(!m.interesting("/usr/share/fonts/a.ttf"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_scan_sees_open_file() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().to_path_buf();
        let f = home.join("abierto.txt");
        std::fs::write(&f, b"x").unwrap();
        let _held = std::fs::File::open(&f).unwrap();
        let mut m = FileMonitor::new(home, "TestLock Examen", None);
        let ev = m.poll();
        assert!(ev.iter().any(|e| e["name"] == "abierto.txt"));
    }
}
