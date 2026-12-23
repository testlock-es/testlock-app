//! testlock-agent: servicio con privilegios que aplica el examen en el equipo del alumno.
//!
//! Uso:
//!   testlock-agent run       # primer plano (systemd, launchd o pruebas)
//!   testlock-agent service   # Windows: punto de entrada del Servicio de Windows
//!   testlock-agent unlock    # desbloqueo de emergencia (administrador)
//!   testlock-agent version

mod agent;
mod api;
mod dns;
mod firewall;
mod ipc;
mod monitor;
mod paths;
#[cfg(windows)]
mod service_windows;

use std::sync::Arc;

use testlock_core::config::TrustedKeys;
use testlock_core::queue::Journal;

/// Clave pública de firma de configuraciones (base64 raw de 32 bytes), fijada al compilar:
///   TESTLOCK_PUBLIC_KEY=... cargo build --release
pub fn trusted_keys() -> TrustedKeys {
    let mut keys = TrustedKeys::new();
    if let Some(k) = option_env!("TESTLOCK_PUBLIC_KEY") {
        keys = keys.with(option_env!("TESTLOCK_SIGNING_KEY_ID").unwrap_or("k1"), k);
    }
    // En compilaciones de desarrollo se permite inyectar la clave al ejecutar.
    if cfg!(debug_assertions) {
        if let Ok(k) = std::env::var("TESTLOCK_PUBLIC_KEY") {
            keys = keys.with(&std::env::var("TESTLOCK_SIGNING_KEY_ID").unwrap_or_else(|_| "k1".into()), &k);
        }
    }
    keys
}

/// Arranca todo y espera a `stop`. Devuelve al detenerse el servicio.
pub async fn run_agent(stop: impl std::future::Future<Output = ()>) -> anyhow::Result<()> {
    std::fs::create_dir_all(paths::data_dir())?;
    let firewall: Arc<dyn firewall::Firewall> = Arc::from(firewall::platform_firewall());
    // Leer el DNS real antes de que el cortafuegos lo redirija (se vuelve a leer al activarlo).
    let upstream = Arc::new(std::sync::RwLock::new(firewall.upstream_dns()));
    let journal = Journal::open(&paths::journal_path())?;
    let agent = agent::Agent::new(journal, firewall.clone(), trusted_keys(), upstream.clone());

    let weak = Arc::downgrade(&agent);
    let proxy = dns::DnsProxy::new(
        agent.config.clone(),
        firewall.clone(),
        upstream,
        Arc::new(move |host, verdict| {
            if let Some(a) = weak.upgrade() {
                a.on_dns_blocked(host, verdict);
            }
        }),
    );
    let port = firewall.dns_listen_port();
    tokio::spawn(async move {
        if let Err(e) = proxy.run(port).await {
            tracing::error!("proxy DNS detenido: {e}");
        }
    });

    agent.spawn_loops();

    let info = ipc::write_info(paths::IPC_PORT)?;
    let handle = tokio::runtime::Handle::current();
    let ipc_agent = agent.clone();
    std::thread::spawn(move || {
        if let Err(e) = ipc::serve(ipc_agent, handle, info) {
            tracing::error!("IPC detenido: {e}");
        }
    });

    stop.await;
    tracing::warn!("deteniendo el agente");
    if agent.active() {
        let _ = agent.record(
            "agent_warning",
            serde_json::json!({ "message": "El servicio de TestLock se ha detenido durante el examen", "tamper": true }),
        );
        agent.upload_once().await;
    }
    // Nunca dejar al alumno sin red al parar el servicio.
    let _ = firewall.release();
    Ok(())
}

/// Ctrl+C, o la señal con la que launchd y systemd paran el servicio (SIGTERM): así se libera la
/// red también al actualizar o desinstalar TestLock.
async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {}
                    _ = term.recv() => {}
                }
            }
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

fn init_logs() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with_target(false)
        .init();
}

fn main() -> anyhow::Result<()> {
    let cmd = std::env::args().nth(1).unwrap_or_else(|| "run".into());
    match cmd.as_str() {
        "version" | "--version" => {
            println!("testlock-agent {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "unlock" => {
            init_logs();
            firewall::platform_firewall().release()?;
            println!("Red desbloqueada.");
            Ok(())
        }
        #[cfg(windows)]
        "service" => service_windows::run(),
        "run" => {
            init_logs();
            let rt = tokio::runtime::Runtime::new()?;
            rt.block_on(run_agent(stop_signal()))
        }
        other => {
            eprintln!("orden desconocida: {other}\nuso: testlock-agent [run|unlock|version]");
            std::process::exit(2);
        }
    }
}
