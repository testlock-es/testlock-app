//! Cortafuegos del examen. Bloquea todo el tráfico saliente salvo:
//! - el propio agente (servidor de TestLock y DNS de subida),
//! - la red local de bucle (loopback),
//! - las IP que el proxy DNS ha resuelto para dominios permitidos.
//!
//! Las reglas no son persistentes: al reiniciar el equipo o al terminar el examen desaparecen.

use std::net::IpAddr;
use std::time::Duration;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

pub trait Firewall: Send + Sync {
    /// Activa el bloqueo y redirige el DNS del sistema al proxy del agente.
    fn engage(&self) -> anyhow::Result<()>;
    /// Permite temporalmente unas IP (respuestas DNS de dominios permitidos).
    fn allow(&self, ips: &[IpAddr], ttl: Duration) -> anyhow::Result<()>;
    /// Quita todas las reglas y restaura el DNS. Debe ser idempotente.
    fn release(&self) -> anyhow::Result<()>;
    /// Servidores DNS reales del equipo (antes de redirigir), para el proxy.
    fn upstream_dns(&self) -> Vec<IpAddr>;
    /// Puerto en el que debe escuchar el proxy DNS.
    fn dns_listen_port(&self) -> u16;
    fn name(&self) -> &'static str;
}

pub fn platform_firewall() -> Box<dyn Firewall> {
    #[cfg(target_os = "linux")]
    return Box::new(linux::NftFirewall::new());
    #[cfg(target_os = "macos")]
    return Box::new(macos::PfFirewall::new());
    #[cfg(target_os = "windows")]
    return Box::new(windows::WfpFirewall::new());
    #[allow(unreachable_code)]
    Box::new(NoopFirewall)
}

/// Sin cortafuegos (pruebas y plataformas no soportadas).
pub struct NoopFirewall;

impl Firewall for NoopFirewall {
    fn engage(&self) -> anyhow::Result<()> {
        Ok(())
    }
    fn allow(&self, _ips: &[IpAddr], _ttl: Duration) -> anyhow::Result<()> {
        Ok(())
    }
    fn release(&self) -> anyhow::Result<()> {
        Ok(())
    }
    fn upstream_dns(&self) -> Vec<IpAddr> {
        fallback_dns()
    }
    fn dns_listen_port(&self) -> u16 {
        crate::paths::DNS_PORT
    }
    fn name(&self) -> &'static str {
        "ninguno"
    }
}

pub fn fallback_dns() -> Vec<IpAddr> {
    vec!["1.1.1.1".parse().unwrap(), "9.9.9.9".parse().unwrap()]
}

/// Ejecuta un comando y devuelve stdout; error con stderr si falla.
#[allow(dead_code)]
pub(crate) fn run(cmd: &str, args: &[&str], stdin: Option<&str>) -> anyhow::Result<String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new(cmd)
        .args(args)
        .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| anyhow::anyhow!("no se pudo ejecutar {cmd}: {e}"))?;
    if let Some(input) = stdin {
        child.stdin.take().unwrap().write_all(input.as_bytes())?;
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        anyhow::bail!("{cmd} {:?} falló: {}", args, String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Como `run`, pero mata el proceso si tarda más de `limit` (la salida se lee en otro hilo para que
/// el proceso no se quede esperando a que alguien vacíe la tubería).
#[allow(dead_code)]
pub(crate) fn run_timeout(cmd: &str, args: &[&str], limit: Duration) -> anyhow::Result<String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let mut child = Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| anyhow::anyhow!("no se pudo ejecutar {cmd}: {e}"))?;
    let mut out = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        s
    });
    let start = std::time::Instant::now();
    loop {
        if child.try_wait()?.is_some() {
            break;
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("{cmd} ha tardado demasiado");
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    // lsof devuelve 1 si algún archivo no se pudo leer: la salida sigue siendo válida.
    Ok(reader.join().unwrap_or_default())
}

/// Guarda estado del cortafuegos en disco para poder restaurar el equipo aunque el agente se cierre de golpe.
#[allow(dead_code)]
pub(crate) fn save_state<T: serde::Serialize>(name: &str, value: &T) {
    let dir = crate::paths::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(text) = serde_json::to_string(value) {
        let _ = std::fs::write(dir.join(format!("{name}.json")), text);
    }
}

#[allow(dead_code)]
pub(crate) fn take_state<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    let path = crate::paths::data_dir().join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path).ok()?;
    let _ = std::fs::remove_file(&path);
    serde_json::from_str(&text).ok()
}
