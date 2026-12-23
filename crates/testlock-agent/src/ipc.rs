//! Comunicación local con la interfaz del alumno: HTTP en 127.0.0.1 con token compartido.
//! La interfaz corre sin privilegios; el agente valida todo lo que recibe.

use std::io::Read;
use std::sync::Arc;

use rand::RngCore;
use serde::{Deserialize, Serialize};
use tiny_http::{Header, Method, Request, Response, Server};

use crate::agent::{Agent, StartRequest};
use crate::paths;

#[derive(Debug, Serialize, Deserialize)]
pub struct IpcInfo {
    pub port: u16,
    pub token: String,
    pub agent_version: String,
}

pub fn write_info(port: u16) -> anyhow::Result<IpcInfo> {
    let mut b = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut b);
    let info = IpcInfo { port, token: hex::encode(b), agent_version: env!("CARGO_PKG_VERSION").into() };
    let dir = paths::shared_dir();
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("ipc.json");
    std::fs::write(&path, serde_json::to_string(&info)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755))?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))?;
    }
    Ok(info)
}

fn json<T: Serialize>(status: u16, body: &T) -> Response<std::io::Cursor<Vec<u8>>> {
    let data = serde_json::to_vec(body).unwrap_or_default();
    Response::from_data(data)
        .with_status_code(status)
        .with_header(Header::from_bytes("Content-Type", "application/json").unwrap())
}

fn error(status: u16, msg: impl Into<String>) -> Response<std::io::Cursor<Vec<u8>>> {
    json(status, &serde_json::json!({ "error": msg.into() }))
}

fn read_body<T: for<'de> Deserialize<'de>>(req: &mut Request) -> Result<T, String> {
    let mut s = String::new();
    req.as_reader().take(4 * 1024 * 1024).read_to_string(&mut s).map_err(|e| e.to_string())?;
    serde_json::from_str(&s).map_err(|e| format!("JSON no válido: {e}"))
}

#[derive(Deserialize)]
struct UiEvent {
    kind: String,
    payload: serde_json::Value,
}

#[derive(Deserialize)]
struct ReceiptReq {
    paths: Vec<String>,
}

#[derive(Deserialize, Default)]
struct FinishReq {
    reason: Option<String>,
}

/// Bucle bloqueante del servidor IPC (se lanza en su propio hilo). Cada petición va en su propio
/// hilo: una lenta (inventario, justificante…) no deja a la interfaz sin respuesta, y un fallo al
/// atender una petición no tumba el servidor (la interfaz diría que el servicio no está en marcha).
pub fn serve(agent: Arc<Agent>, rt: tokio::runtime::Handle, info: IpcInfo) -> anyhow::Result<()> {
    let server = Server::http(("127.0.0.1", info.port)).map_err(|e| anyhow::anyhow!("IPC: {e}"))?;
    tracing::info!("IPC escuchando en 127.0.0.1:{}", info.port);
    let token = Arc::new(info.token);
    for req in server.incoming_requests() {
        let agent = agent.clone();
        let rt = rt.clone();
        let token = token.clone();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| handle(req, &agent, &rt, &token)));
            if r.is_err() {
                tracing::error!("IPC: fallo al atender una petición");
            }
        });
    }
    Ok(())
}

fn handle(mut req: Request, agent: &Arc<Agent>, rt: &tokio::runtime::Handle, token: &str) {
    {
        let authorized = req
            .headers()
            .iter()
            .any(|h| h.field.equiv("X-TestLock-Token") && h.value.as_str() == token);
        if !authorized {
            let _ = req.respond(error(401, "token no válido"));
            return;
        }
        let url = req.url().split('?').next().unwrap_or("").to_string();
        let method = req.method().clone();
        let resp = match (method, url.as_str()) {
            (Method::Get, "/status") => json(200, &agent.status()),
            (Method::Get, "/device") => json(
                200,
                &serde_json::json!({
                    "fingerprint": crate::monitor::device::fingerprint(),
                    "os": testlock_core::config::Platform::current().as_str(),
                    "agent_version": env!("CARGO_PKG_VERSION"),
                    "info": crate::monitor::device::info(),
                }),
            ),
            (Method::Post, "/session/start") => match read_body::<StartRequest>(&mut req) {
                Ok(r) => match agent.start(r) {
                    Ok(st) => json(200, &st),
                    Err(e) => error(409, e),
                },
                Err(e) => error(400, e),
            },
            (Method::Post, "/event") => match read_body::<UiEvent>(&mut req) {
                Ok(ev) => match agent.ui_event(&ev.kind, ev.payload) {
                    Ok(()) => json(200, &serde_json::json!({ "ok": true })),
                    Err(e) => error(400, e),
                },
                Err(e) => error(400, e),
            },
            (Method::Post, "/inventory") => json(200, &agent.refresh_inventory()),
            (Method::Post, "/receipt") => match read_body::<ReceiptReq>(&mut req) {
                Ok(r) => match rt.block_on(agent.prepare_receipt(r.paths)) {
                    Ok(file) => json(200, &file),
                    Err(e) => error(409, e),
                },
                Err(e) => error(400, e),
            },
            (Method::Get, "/log") => json(200, &rt.block_on(agent.export_log())),
            (Method::Post, "/finish") => {
                let r: FinishReq = read_body(&mut req).unwrap_or_default();
                json(200, &rt.block_on(agent.finish(r.reason.as_deref().unwrap_or("student"))))
            }
            _ => error(404, "ruta desconocida"),
        };
        let _ = req.respond(resp);
    }
}
