//! Estado del agente durante un examen y bucles de trabajo.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use testlock_core::chain::Chain;
use testlock_core::config::{ExamConfig, HostVerdict, Policy, TrustedKeys};
use testlock_core::queue::Journal;
use testlock_core::receipt::ReceiptFile;
use testlock_core::{SignedConfig, WireEvent};
use tokio::sync::Notify;

use crate::api::{Api, ApiError, ServerInfo};
use crate::firewall::Firewall;
use crate::monitor::{files, process::ProcessMonitor, vm};

/// Lo que la interfaz envía al agente tras unirse al examen (join-exam).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartRequest {
    pub server: ServerInfo,
    pub session_id: String,
    pub token: String,
    pub student_name: String,
    pub last_seq: u64,
    pub last_hash: String,
    #[serde(default)]
    pub extra_minutes: u32,
    pub config: SignedConfig,
    /// Usuario del sistema del alumno (para atribuir procesos y archivos).
    pub os_user: Option<String>,
    pub home_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SessionMeta {
    req: StartRequest,
    signed: SignedConfig,
    extra_minutes: u32,
    finished: bool,
    finish_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Status {
    /// idle | active | finished
    pub state: String,
    pub session_id: Option<String>,
    pub student_name: Option<String>,
    pub exam_title: Option<String>,
    pub mode: Option<String>,
    pub starts_at: Option<DateTime<Utc>>,
    pub ends_at: Option<DateTime<Utc>>,
    pub config_version: Option<u32>,
    pub online: bool,
    pub pending_events: u64,
    pub last_error: Option<String>,
    pub firewall: String,
    pub firewall_engaged: bool,
    pub exam_folder: Option<String>,
    pub finish_reason: Option<String>,
    pub config: Option<ExamConfig>,
}

#[derive(Default)]
struct Runtime {
    online: bool,
    last_error: Option<String>,
    engaged: bool,
    exam_folder: Option<PathBuf>,
    net_baseline: Option<Vec<String>>,
}

pub struct Agent {
    journal: Mutex<Journal>,
    pub config: Arc<RwLock<Option<ExamConfig>>>,
    session: Mutex<Option<SessionMeta>>,
    pub firewall: Arc<dyn Firewall>,
    keys: TrustedKeys,
    rt: Mutex<Runtime>,
    /// Vigilancia de procesos y archivos, aparte de `rt`: su sondeo puede tardar (lsof, hashes) y
    /// el estado que pide la interfaz no debe esperar por él.
    processes: Mutex<Option<ProcessMonitor>>,
    files: Mutex<Option<files::FileMonitor>>,
    /// Servidores DNS reales que usa el proxy; se vuelven a leer al activar el bloqueo (la red
    /// puede haber cambiado desde que arrancó el servicio).
    pub upstream: Arc<RwLock<Vec<std::net::IpAddr>>>,
    wake: Notify,
}

/// Tipos de evento que puede registrar la interfaz (navegador de examen).
pub const UI_EVENT_KINDS: &[&str] = &[
    "url_visit",
    "url_blocked",
    "download",
    "submission",
    "focus_change",
    "display_change",
    "desktop_change",
    "agent_warning",
    "app_closed",
    "browser_reloaded",
];

const SESSION_KEY: &str = "session";
const END_GRACE: i64 = 2;

impl Agent {
    pub fn new(
        journal: Journal,
        firewall: Arc<dyn Firewall>,
        keys: TrustedKeys,
        upstream: Arc<RwLock<Vec<std::net::IpAddr>>>,
    ) -> Arc<Self> {
        let session: Option<SessionMeta> = journal.get_meta(SESSION_KEY).ok().flatten();
        let agent = Arc::new(Self {
            journal: Mutex::new(journal),
            config: Arc::new(RwLock::new(None)),
            session: Mutex::new(None),
            firewall,
            keys,
            rt: Mutex::new(Runtime::default()),
            processes: Mutex::new(None),
            files: Mutex::new(None),
            upstream,
            wake: Notify::new(),
        });
        agent.recover(session);
        agent
    }

    /// Al arrancar: reanudar un examen en curso o limpiar reglas que hayan quedado.
    fn recover(&self, session: Option<SessionMeta>) {
        let Some(meta) = session.filter(|m| !m.finished) else {
            let _ = self.firewall.release();
            return;
        };
        match meta.signed.verify(&self.keys) {
            Ok(cfg) if Utc::now() < cfg.effective_end(meta.extra_minutes) + chrono::Duration::minutes(END_GRACE) => {
                tracing::info!("reanudando la sesión {}", meta.req.session_id);
                *self.config.write().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(cfg.clone());
                *self.session.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(meta.clone());
                self.start_monitors(&meta.req, &cfg);
                let _ = self.engage();
                let _ = self.record("agent_warning", json!({ "message": "El agente se ha reiniciado y ha reanudado la sesión" }));
            }
            _ => {
                *self.session.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(meta);
                let _ = self.finish_local("time");
            }
        }
    }

    fn engage(&self) -> anyhow::Result<()> {
        // DNS real de ahora (antes de redirigirlo), salvo que solo queden los de reserva.
        let fresh = self.firewall.upstream_dns();
        if !fresh.is_empty() && fresh != crate::firewall::fallback_dns() {
            *self.upstream.write().unwrap_or_else(std::sync::PoisonError::into_inner) = fresh;
        }
        let r = self.firewall.engage();
        let mut rt = self.rt.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        rt.engaged = r.is_ok();
        if let Err(e) = &r {
            rt.last_error = Some(format!("No se pudo activar el bloqueo de red: {e}"));
        }
        r
    }

    pub fn record(&self, kind: &str, payload: serde_json::Value) -> anyhow::Result<WireEvent> {
        let ev = self.journal.lock().unwrap_or_else(std::sync::PoisonError::into_inner).record(Utc::now(), kind, &payload)?;
        if matches!(kind, "submission" | "submission_prepared" | "session_finished" | "vm_detected") {
            self.wake.notify_one();
        }
        Ok(ev)
    }

    pub fn active(&self) -> bool {
        self.session.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref().map(|s| !s.finished).unwrap_or(false)
    }

    fn api(&self) -> Option<Api> {
        let s = self.session.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let m = s.as_ref()?;
        Some(Api::new(m.req.server.clone(), m.req.token.clone()))
    }

    fn save_session(&self) {
        if let Some(m) = self.session.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref() {
            let _ = self.journal.lock().unwrap_or_else(std::sync::PoisonError::into_inner).set_meta(SESSION_KEY, m);
        }
    }

    fn start_monitors(&self, req: &StartRequest, cfg: &ExamConfig) {
        let fm = files::FileMonitor::new(PathBuf::from(&req.home_dir), &cfg.files.exam_folder_name, req.os_user.clone());
        let folder = fm.exam_folder().to_path_buf();
        *self.processes.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(ProcessMonitor::new(req.os_user.clone()));
        *self.files.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(fm);
        let mut rt = self.rt.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        rt.exam_folder = Some(folder);
        rt.net_baseline = Some(interfaces());
    }

    /// Empieza (o reanuda tras reinstalar) la sesión de examen.
    pub fn start(&self, req: StartRequest) -> Result<Status, String> {
        let cfg = req.config.verify(&self.keys).map_err(|e| format!("Configuración del examen no válida: {e}"))?;
        if Utc::now() > cfg.effective_end(req.extra_minutes) {
            return Err("El examen ya ha terminado".into());
        }

        let same_session = self
            .session
            .lock()
            .unwrap()
            .as_ref()
            .map(|m| m.req.session_id == req.session_id)
            .unwrap_or(false);
        {
            let mut j = self.journal.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            // Si es la misma sesión y el diario local va por delante, se conserva (no perder eventos).
            let keep = same_session && j.chain().map(|c| c.last_seq >= req.last_seq).unwrap_or(false);
            if !keep {
                let chain = if req.last_seq == 0 { Chain::new(&req.session_id) } else { Chain::resume(req.last_seq, req.last_hash.clone()) };
                j.start_session(&chain).map_err(|e| e.to_string())?;
            }
        }

        let meta = SessionMeta {
            signed: req.config.clone(),
            extra_minutes: req.extra_minutes,
            req: req.clone(),
            finished: false,
            finish_reason: None,
        };
        *self.session.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(meta);
        self.save_session();
        *self.config.write().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(cfg.clone());

        let _ = self.record(
            "session_started",
            json!({
                "agent_version": env!("CARGO_PKG_VERSION"),
                "os": testlock_core::config::Platform::current().as_str(),
                "firewall": self.firewall.name(),
                "resumed": same_session,
                "device": crate::monitor::device::info(),
            }),
        );
        let _ = self.record("config_applied", json!({ "version": cfg.version }));

        let indicators = vm::detect();
        if !indicators.is_empty() {
            let _ = self.record("vm_detected", json!({ "indicators": indicators }));
            if cfg.detection.vm == Policy::Block {
                let _ = self.finish_local("vm_blocked");
                self.wake.notify_one();
                return Err("TestLock no puede usarse dentro de una máquina virtual. Usa tu equipo directamente.".into());
            }
        }

        self.start_monitors(&req, &cfg);
        self.refresh_inventory();
        if let Err(e) = self.engage() {
            let _ = self.record("agent_warning", json!({ "message": format!("Bloqueo de red no disponible: {e}") }));
        }
        self.wake.notify_one();
        Ok(self.status())
    }

    /// Inventario de la carpeta del examen (apuntes permitidos).
    pub fn refresh_inventory(&self) -> Vec<files::InventoryItem> {
        let folder = self.rt.lock().unwrap_or_else(std::sync::PoisonError::into_inner).exam_folder.clone();
        let Some(folder) = folder else { return vec![] };
        let _ = std::fs::create_dir_all(&folder);
        let items = files::inventory(&folder);
        if let Some(f) = self.files.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_mut() {
            f.set_inventory(&items);
        }
        let _ = self.record("file_inventory", json!({ "folder": folder.to_string_lossy(), "files": items }));
        items
    }

    pub fn ui_event(&self, kind: &str, payload: serde_json::Value) -> Result<(), String> {
        if !UI_EVENT_KINDS.contains(&kind) {
            return Err(format!("tipo de evento no permitido: {kind}"));
        }
        if !self.active() {
            return Err("No hay ningún examen activo".into());
        }
        if kind == "download" {
            if let Some(name) = payload.get("name").and_then(|v| v.as_str()) {
                if let Some(f) = self.files.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_mut() {
                    f.downloads.insert(name.to_ascii_lowercase());
                }
            }
        }
        self.record(kind, payload).map(|_| ()).map_err(|e| e.to_string())
    }

    /// Justificante de entrega: el agente calcula los hashes (no se fía de la interfaz).
    pub async fn prepare_receipt(&self, paths: Vec<String>) -> Result<ReceiptFile, String> {
        if !self.active() {
            return Err("No hay ningún examen activo".into());
        }
        let mut list = Vec::new();
        for p in &paths {
            let path = PathBuf::from(p);
            let meta = std::fs::metadata(&path).map_err(|_| format!("No se encuentra el archivo {p}"))?;
            let sha = files::sha256_file(&path).ok_or_else(|| format!("No se puede leer {p} (máximo 200 MB)"))?;
            list.push(json!({
                "name": path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                "size": meta.len(),
                "sha256": sha,
            }));
        }
        let files = serde_json::Value::Array(list);
        self.record("submission_prepared", json!({ "files": files })).map_err(|e| e.to_string())?;
        self.upload_once().await;
        let api = self.api().ok_or("Sesión no disponible")?;
        let r = api.receipt(&files).await.map_err(|e| format!("No se pudo obtener el justificante: {e}"))?;
        Ok(ReceiptFile { receipt_text: r.receipt_text, signature: r.signature, key_id: r.key_id })
    }

    /// Registro completo de la sesión (archivo que el alumno puede adjuntar).
    /// Antes de exportarlo se sube lo pendiente y se pide al servidor que selle el final de la
    /// cadena: con el sello, el profesorado puede comprobar que la copia no se ha tocado.
    pub async fn export_log(&self) -> serde_json::Value {
        // Sin conexión no se hace esperar al alumno: como mucho unos segundos.
        let _ = tokio::time::timeout(Duration::from_secs(8), async {
            for _ in 0..5 {
                self.upload_once().await;
                if self.journal.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pending_count().unwrap_or(0) == 0 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(400)).await;
            }
        })
        .await;
        let (events, chain) = {
            let j = self.journal.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            (j.all_events().unwrap_or_default(), j.chain().ok())
        };
        let (seal, seal_error) = match (&chain, self.api()) {
            (Some(c), Some(api)) => match tokio::time::timeout(Duration::from_secs(10), api.log_seal(c.last_seq, &c.last_hash))
                .await
                .unwrap_or_else(|_| Err(ApiError::Network("sin respuesta del servidor".into())))
            {
                Ok(r) => (Some(ReceiptFile { receipt_text: r.receipt_text, signature: r.signature, key_id: r.key_id }), None),
                Err(e) => (None, Some(format!("No se pudo sellar el registro: {e}"))),
            },
            _ => (None, Some("No hay sesión con el servidor".to_string())),
        };
        let s = self.session.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        json!({
            "type": "testlock-log",
            "v": 2,
            "session_id": s.as_ref().map(|m| m.req.session_id.clone()),
            "student_name": s.as_ref().map(|m| m.req.student_name.clone()),
            "exported_at": Utc::now(),
            "chain_head": chain,
            "seal": seal,
            "seal_error": seal_error,
            "events": events,
        })
    }

    pub fn status(&self) -> Status {
        let s = self.session.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let cfg = self.config.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let rt = self.rt.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let pending = self.journal.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pending_count().unwrap_or(0);
        let state = match &s {
            None => "idle",
            Some(m) if m.finished => "finished",
            Some(_) => "active",
        };
        Status {
            state: state.into(),
            session_id: s.as_ref().map(|m| m.req.session_id.clone()),
            student_name: s.as_ref().map(|m| m.req.student_name.clone()),
            exam_title: cfg.as_ref().map(|c| c.title.clone()),
            mode: cfg.as_ref().map(|c| format!("{:?}", c.mode).to_lowercase()),
            starts_at: cfg.as_ref().map(|c| c.starts_at),
            ends_at: cfg.as_ref().zip(s.as_ref()).map(|(c, m)| c.effective_end(m.extra_minutes)),
            config_version: cfg.as_ref().map(|c| c.version),
            online: rt.online,
            pending_events: pending,
            last_error: rt.last_error.clone(),
            firewall: self.firewall.name().into(),
            firewall_engaged: rt.engaged,
            exam_folder: rt.exam_folder.as_ref().map(|f| f.to_string_lossy().to_string()),
            finish_reason: s.as_ref().and_then(|m| m.finish_reason.clone()),
            config: cfg,
        }
    }

    /// Termina en local: registra, libera la red y deja de vigilar. El envío pendiente sigue.
    fn finish_local(&self, reason: &str) -> anyhow::Result<()> {
        {
            let mut s = self.session.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(m) = s.as_mut() else { return Ok(()) };
            if m.finished {
                return Ok(());
            }
            m.finished = true;
            m.finish_reason = Some(reason.to_string());
        }
        let _ = self.record("session_finished", json!({ "reason": reason }));
        self.save_session();
        let _ = self.firewall.release();
        *self.config.write().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        let mut rt = self.rt.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        rt.engaged = false;
        rt.exam_folder = None;
        rt.net_baseline = None;
        drop(rt);
        *self.processes.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        *self.files.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        Ok(())
    }

    pub async fn finish(&self, reason: &str) -> Status {
        let _ = self.finish_local(reason);
        // Intentar vaciar la cola durante unos segundos.
        for _ in 0..10 {
            self.upload_once().await;
            if self.journal.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pending_count().unwrap_or(0) == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        self.status()
    }

    /// Desbloqueo de emergencia (orden del profesor o del administrador del equipo).
    pub fn emergency_unlock(&self, by: &str) {
        let _ = self.firewall.release();
        self.rt.lock().unwrap_or_else(std::sync::PoisonError::into_inner).engaged = false;
        let _ = self.record("agent_warning", json!({ "message": format!("Desbloqueo de emergencia ({by})") }));
    }

    // -----------------------------------------------------------------------------------------
    // Bucles
    // -----------------------------------------------------------------------------------------

    pub async fn upload_once(&self) {
        let Some(api) = self.api() else { return };
        loop {
            let batch = self.journal.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pending(200).unwrap_or_default();
            if batch.is_empty() {
                return;
            }
            match api.ingest(&batch).await {
                Ok(r) => {
                    let _ = self.journal.lock().unwrap_or_else(std::sync::PoisonError::into_inner).ack_up_to(r.last_seq);
                    let mut rt = self.rt.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    rt.online = true;
                    if rt.last_error.as_deref().map(|e| e.starts_with("Servidor")).unwrap_or(false) {
                        rt.last_error = None;
                    }
                    if batch.len() < 200 {
                        return;
                    }
                }
                Err(e) => {
                    if let Some(expected) = e.expected_seq() {
                        let j = self.journal.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        let _ = j.ack_up_to(expected.saturating_sub(1));
                        let _ = j.resend_from(expected);
                    }
                    let mut rt = self.rt.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    match &e {
                        ApiError::Network(_) => rt.online = false,
                        _ => rt.last_error = Some(format!("Servidor: {e}")),
                    }
                    return;
                }
            }
        }
    }

    async fn heartbeat_once(&self) {
        let Some(api) = self.api() else { return };
        if !self.active() {
            return;
        }
        let applied = self.config.read().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref().map(|c| c.version).unwrap_or(0);
        let last_seq = self.journal.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chain().map(|c| c.last_seq).unwrap_or(0);
        match api.heartbeat(applied, last_seq).await {
            Ok(hb) => {
                self.rt.lock().unwrap_or_else(std::sync::PoisonError::into_inner).online = true;
                {
                    let mut s = self.session.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    if let Some(m) = s.as_mut() {
                        m.extra_minutes = hb.extra_minutes;
                    }
                }
                if let Some(signed) = hb.config {
                    self.apply_config(signed);
                }
                match hb.command.as_deref() {
                    Some("end") => {
                        self.finish("server").await;
                    }
                    Some("unlock") => {
                        if self.rt.lock().unwrap_or_else(std::sync::PoisonError::into_inner).engaged {
                            self.emergency_unlock("profesor");
                        }
                    }
                    _ => {}
                }
                self.save_session();
            }
            Err(ApiError::Network(_)) => self.rt.lock().unwrap_or_else(std::sync::PoisonError::into_inner).online = false,
            Err(e) => self.rt.lock().unwrap_or_else(std::sync::PoisonError::into_inner).last_error = Some(format!("Servidor: {e}")),
        }
    }

    /// Nueva configuración publicada por el profesor durante el examen.
    fn apply_config(&self, signed: SignedConfig) {
        let current = self.config.read().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref().map(|c| c.version).unwrap_or(0);
        if signed.version <= current {
            return;
        }
        match signed.verify(&self.keys) {
            Ok(cfg) => {
                tracing::info!("aplicando configuración v{}", cfg.version);
                *self.config.write().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(cfg.clone());
                if let Some(m) = self.session.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_mut() {
                    m.signed = signed;
                }
                // Reiniciar el cortafuegos vacía las IP ya abiertas (por si ahora algo está prohibido).
                let _ = self.engage();
                let _ = self.record("config_applied", json!({ "version": cfg.version, "live": true }));
            }
            Err(e) => {
                let _ = self.record(
                    "agent_warning",
                    json!({ "message": format!("Configuración recibida con firma no válida: {e}"), "tamper": true }),
                );
            }
        }
    }

    fn monitor_once(&self, with_files: bool) {
        let Some(cfg) = self.config.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone() else { return };
        let (proc_events, file_events, net_events) = {
            let p = self.processes.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_mut().map(|m| m.poll(&cfg)).unwrap_or_default();
            let f = if with_files { self.files.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_mut().map(|m| m.poll()).unwrap_or_default() } else { vec![] };
            let mut n = Vec::new();
            if with_files {
                let current = interfaces();
                let mut rt = self.rt.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                if let Some(base) = rt.net_baseline.as_mut() {
                    for iface in current {
                        if !base.contains(&iface) {
                            n.push(json!({ "interface": iface, "vpn": is_tunnel(&iface) }));
                            base.push(iface);
                        }
                    }
                }
            }
            (p, f, n)
        };
        for e in proc_events {
            let _ = self.record(e.kind, e.payload);
        }
        for f in file_events {
            let _ = self.record("file_open", f);
        }
        for n in net_events {
            let _ = self.record("network_change", n);
        }
    }

    fn check_end(&self) -> bool {
        let s = self.session.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let cfg = self.config.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        match (s, cfg) {
            (Some(m), Some(c)) if !m.finished => {
                Utc::now() > c.effective_end(m.extra_minutes) + chrono::Duration::minutes(END_GRACE)
            }
            _ => false,
        }
    }

    /// Lanza los bucles en segundo plano. Funcionan siempre; sin examen activo no hacen nada.
    pub fn spawn_loops(self: &Arc<Self>) {
        let me = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = me.wake.notified() => {}
                    _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                }
                me.upload_once().await;
            }
        });

        let me = self.clone();
        tokio::spawn(async move {
            loop {
                let secs = me.config.read().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref().map(|c| c.heartbeat_seconds).unwrap_or(10).clamp(5, 60);
                tokio::time::sleep(Duration::from_secs(secs as u64)).await;
                me.heartbeat_once().await;
                if me.check_end() {
                    me.finish("time").await;
                }
            }
        });

        let me = self.clone();
        tokio::spawn(async move {
            let mut tick: u64 = 0;
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                tick += 1;
                let me2 = me.clone();
                let _ = tokio::task::spawn_blocking(move || me2.monitor_once(tick % 3 == 0)).await;
            }
        });
    }

    /// Para el proxy DNS: registrar un intento bloqueado.
    pub fn on_dns_blocked(&self, host: String, verdict: HostVerdict) {
        if self.active() {
            let reason = match verdict {
                HostVerdict::Ai => "ai",
                HostVerdict::Blocked => "blocked",
                _ => "not_allowed",
            };
            let _ = self.record("net_blocked", json!({ "host": host, "reason": reason, "source": "dns" }));
        }
    }
}

fn interfaces() -> Vec<String> {
    let nets = sysinfo::Networks::new_with_refreshed_list();
    let mut v: Vec<String> = nets.keys().cloned().collect();
    v.sort();
    v
}

fn is_tunnel(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    ["tun", "tap", "wg", "utun", "ppp", "ipsec", "tailscale", "zt", "nordlynx", "proton", "wireguard", "openvpn"]
        .iter()
        .any(|p| l.starts_with(p) || l.contains(p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::firewall::NoopFirewall;
    use base64::Engine as _;

    fn signed_paper(version: u32, ends_in_hours: i64) -> (SignedConfig, TrustedKeys) {
        use ed25519_dalek::{Signer, SigningKey};
        let key = SigningKey::from_bytes(&[3u8; 32]);
        let mut v: serde_json::Value =
            serde_json::from_str(include_str!("../../testlock-core/tests/fixtures/config_paper.json")).unwrap();
        v["version"] = json!(version);
        v["starts_at"] = json!(Utc::now() - chrono::Duration::minutes(5));
        v["ends_at"] = json!(Utc::now() + chrono::Duration::hours(ends_in_hours));
        v["detection"]["vm"] = json!("alert");
        let text = serde_json::to_string(&v).unwrap();
        let sig = base64::engine::general_purpose::STANDARD.encode(key.sign(text.as_bytes()).to_bytes());
        let keys = TrustedKeys::new()
            .with("k1", &base64::engine::general_purpose::STANDARD.encode(key.verifying_key().to_bytes()));
        (SignedConfig { text, signature: sig, key_id: "k1".into(), version }, keys)
    }

    fn request(cfg: SignedConfig, home: &str) -> StartRequest {
        StartRequest {
            server: ServerInfo { base_url: "http://127.0.0.1:9".into(), anon_key: "anon".into() },
            session_id: "s-1".into(),
            token: "t".repeat(64),
            student_name: "Lucía Pérez".into(),
            last_seq: 0,
            last_hash: testlock_core::chain::genesis_hash("s-1"),
            extra_minutes: 0,
            config: cfg,
            os_user: None,
            home_dir: home.into(),
        }
    }

    #[tokio::test]
    async fn start_record_finish_and_recover() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("j.db");
        let (cfg, keys) = signed_paper(1, 1);
        {
            let agent = Agent::new(Journal::open(&db).unwrap(), Arc::new(NoopFirewall), keys.clone(), Default::default());
            let st = agent.start(request(cfg.clone(), &dir.path().to_string_lossy())).unwrap();
            assert_eq!(st.state, "active");
            assert!(st.exam_folder.unwrap().ends_with("TestLock Examen"));
            agent.ui_event("url_visit", json!({"url": "https://poliformat.upv.es"})).unwrap();
            assert!(agent.ui_event("process_start", json!({})).is_err(), "la UI no puede inventar procesos");
            agent.on_dns_blocked("chatgpt.com".into(), HostVerdict::Ai);
        }
        // Reinicio del agente: la sesión sigue activa y la cadena es válida
        let agent = Agent::new(Journal::open(&db).unwrap(), Arc::new(NoopFirewall), keys.clone(), Default::default());
        assert!(agent.active());
        let log = agent.export_log().await;
        assert!(log["seal"].is_null(), "sin servidor no hay sello");
        let events: Vec<WireEvent> = serde_json::from_value(log["events"].clone()).unwrap();
        let kinds: Vec<&str> = events.iter().map(|e| e.kind.as_str()).collect();
        assert!(kinds.contains(&"session_started"));
        assert!(kinds.contains(&"file_inventory"));
        assert!(kinds.contains(&"net_blocked"));
        assert_eq!(*kinds.last().unwrap(), "agent_warning");
        Chain::new("s-1").verify(&events).unwrap();

        // Config nueva en directo
        let (cfg2, _) = signed_paper(2, 1);
        agent.apply_config(cfg2);
        assert_eq!(agent.status().config_version, Some(2));

        let st = agent.finish("student").await;
        assert_eq!(st.state, "finished");
        assert!(agent.config.read().unwrap_or_else(std::sync::PoisonError::into_inner).is_none(), "sin config tras terminar: el DNS vuelve a ser libre");
    }

    #[tokio::test]
    async fn rejects_bad_signature_and_finished_exam() {
        let dir = tempfile::tempdir().unwrap();
        let (mut cfg, keys) = signed_paper(1, 1);
        cfg.text = cfg.text.replace("\"allow_ai\":false", "\"allow_ai\":true");
        let agent = Agent::new(Journal::in_memory().unwrap(), Arc::new(NoopFirewall), keys.clone(), Default::default());
        assert!(agent.start(request(cfg, &dir.path().to_string_lossy())).is_err());
        let (old, keys) = signed_paper(1, -1);
        let agent = Agent::new(Journal::in_memory().unwrap(), Arc::new(NoopFirewall), keys, Default::default());
        assert!(agent.start(request(old, &dir.path().to_string_lossy())).is_err());
    }
}
