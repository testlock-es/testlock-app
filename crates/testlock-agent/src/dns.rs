//! Proxy DNS del examen.
//!
//! Todo el DNS del equipo pasa por aquí durante el examen. Para cada nombre:
//! - si está permitido, se reenvía al DNS real y las IP de la respuesta se abren en el cortafuegos;
//! - si no, se responde NXDOMAIN y se registra un intento bloqueado (con el dominio).
//! Así el registro dice "intentó abrir chatgpt.com" aunque el intento venga de cualquier app.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use hickory_proto::op::{Message, MessageType, ResponseCode};
use hickory_proto::rr::RData;
use testlock_core::config::{ExamConfig, HostVerdict};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket};

use crate::firewall::Firewall;

/// Decisión sobre un nombre consultado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Forward,
    Refuse { report: bool, verdict: HostVerdict },
}

pub fn decide(cfg: &ExamConfig, name: &str) -> Decision {
    let host = name.trim_end_matches('.').to_ascii_lowercase();
    // Nombres sin punto, .local, búsquedas inversas: se rechazan sin registrar (ruido de red).
    let noise = !host.contains('.') || host.ends_with(".local") || host.ends_with(".arpa") || host.ends_with(".lan");
    let verdict = cfg.host_verdict(&host);
    if verdict.allowed() {
        Decision::Forward
    } else {
        Decision::Refuse { report: !noise, verdict }
    }
}

/// Eventos que el proxy entrega al agente.
pub type BlockedSink = Arc<dyn Fn(String, HostVerdict) + Send + Sync>;

pub struct DnsProxy {
    pub config: Arc<RwLock<Option<ExamConfig>>>,
    pub firewall: Arc<dyn Firewall>,
    /// Servidores DNS reales (el agente los vuelve a leer al activar el bloqueo).
    pub upstream: Arc<RwLock<Vec<IpAddr>>>,
    pub on_blocked: BlockedSink,
    /// Evita inundar el registro: un aviso por dominio cada 10 min.
    last_report: Mutex<HashMap<String, Instant>>,
}

impl DnsProxy {
    pub fn new(
        config: Arc<RwLock<Option<ExamConfig>>>,
        firewall: Arc<dyn Firewall>,
        upstream: Arc<RwLock<Vec<IpAddr>>>,
        on_blocked: BlockedSink,
    ) -> Arc<Self> {
        Arc::new(Self { config, firewall, upstream, on_blocked, last_report: Mutex::new(HashMap::new()) })
    }

    pub async fn run(self: Arc<Self>, port: u16) -> anyhow::Result<()> {
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
        let udp = Arc::new(UdpSocket::bind(addr).await?);
        let tcp = TcpListener::bind(addr).await?;
        tracing::info!("proxy DNS escuchando en {addr}");

        let me = self.clone();
        let tcp_task = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = tcp.accept().await else { continue };
                let me = me.clone();
                tokio::spawn(async move {
                    let mut len = [0u8; 2];
                    if stream.read_exact(&mut len).await.is_err() {
                        return;
                    }
                    let mut buf = vec![0u8; u16::from_be_bytes(len) as usize];
                    if stream.read_exact(&mut buf).await.is_err() {
                        return;
                    }
                    if let Some(resp) = me.handle(&buf).await {
                        let _ = stream.write_all(&(resp.len() as u16).to_be_bytes()).await;
                        let _ = stream.write_all(&resp).await;
                    }
                });
            }
        });

        let mut buf = vec![0u8; 4096];
        loop {
            let (n, peer) = match udp.recv_from(&mut buf).await {
                Ok(x) => x,
                Err(_) => continue,
            };
            let query = buf[..n].to_vec();
            let me = self.clone();
            let udp = udp.clone();
            tokio::spawn(async move {
                if let Some(resp) = me.handle(&query).await {
                    let _ = udp.send_to(&resp, peer).await;
                }
            });
            if tcp_task.is_finished() {
                anyhow::bail!("el servidor DNS TCP se ha detenido");
            }
        }
    }

    /// Procesa una consulta en formato wire y devuelve la respuesta.
    pub async fn handle(&self, query: &[u8]) -> Option<Vec<u8>> {
        let msg = Message::from_vec(query).ok()?;
        let name = msg.queries().first()?.name().to_ascii();
        let decision = match self.config.read().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref() {
            Some(cfg) => decide(cfg, &name),
            // Sin examen activo el cortafuegos no está puesto: reenviar.
            None => Decision::Forward,
        };
        match decision {
            Decision::Forward => {
                let resp = self.forward(query).await?;
                if let Ok(parsed) = Message::from_vec(&resp) {
                    let mut ips = Vec::new();
                    let mut ttl = 300u32;
                    for rec in parsed.answers() {
                        ttl = ttl.min(rec.ttl().max(60));
                        match rec.data() {
                            Some(RData::A(a)) => ips.push(IpAddr::V4(a.0)),
                            Some(RData::AAAA(a)) => ips.push(IpAddr::V6(a.0)),
                            _ => {}
                        }
                    }
                    if !ips.is_empty() {
                        // Antes de responder: si no, la primera conexión choca con el cortafuegos y
                        // el navegador espera a reintentar. Fuera de los hilos de tokio (pfctl, nft…
                        // son procesos externos y bloquearían el resto de consultas).
                        // Margen: algunas apps reutilizan la IP más allá del TTL.
                        let fw = self.firewall.clone();
                        let ttl = Duration::from_secs(ttl as u64 + 600);
                        let _ = tokio::task::spawn_blocking(move || fw.allow(&ips, ttl)).await;
                    }
                }
                Some(resp)
            }
            Decision::Refuse { report, verdict } => {
                if report && self.should_report(&name) {
                    (self.on_blocked)(name.trim_end_matches('.').to_ascii_lowercase(), verdict);
                }
                let mut out = Message::new();
                out.set_id(msg.id())
                    .set_message_type(MessageType::Response)
                    .set_op_code(msg.op_code())
                    .set_recursion_desired(msg.recursion_desired())
                    .set_recursion_available(true)
                    .set_response_code(ResponseCode::NXDomain);
                out.add_queries(msg.queries().to_vec());
                out.to_vec().ok()
            }
        }
    }

    fn should_report(&self, name: &str) -> bool {
        let mut map = self.last_report.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = Instant::now();
        match map.get(name) {
            Some(t) if now.duration_since(*t) < Duration::from_secs(600) => false,
            _ => {
                map.insert(name.to_string(), now);
                true
            }
        }
    }

    /// Pregunta a todos los servidores DNS a la vez. Antes se probaban de uno en uno con 3 s de
    /// espera: si el primero era de un adaptador desconectado (VPN, máquina virtual…), cada web
    /// tardaba segundos en empezar a cargar.
    /// - Gana la primera respuesta válida (NOERROR o NXDOMAIN): un servidor que contesta deprisa
    ///   «REFUSED» o «SERVFAIL» (resolvedores de una VPN, de otra red…) ya no deja sin web al alumno.
    /// - Si en 1,2 s nadie ha contestado bien (DNS de otra red, caído o filtrado), se pregunta
    ///   también a los DNS públicos de reserva.
    async fn forward(&self, query: &[u8]) -> Option<Vec<u8>> {
        let upstream = self.upstream.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let (tx, mut rx) = tokio::sync::mpsc::channel::<Vec<u8>>(16);
        let ask = |servers: Vec<IpAddr>| {
            for server in servers {
                let tx = tx.clone();
                let q = query.to_vec();
                tokio::spawn(async move {
                    let bind: SocketAddr = if server.is_ipv4() { "0.0.0.0:0".parse().unwrap() } else { "[::]:0".parse().unwrap() };
                    let Ok(sock) = UdpSocket::bind(bind).await else { return };
                    if sock.send_to(&q, SocketAddr::new(server, 53)).await.is_err() {
                        return;
                    }
                    let mut buf = vec![0u8; 4096];
                    if let Ok(Ok((n, _))) = tokio::time::timeout(Duration::from_secs(3), sock.recv_from(&mut buf)).await {
                        buf.truncate(n);
                        let _ = tx.send(buf).await;
                    }
                });
            }
        };
        let fallback: Vec<IpAddr> = crate::firewall::fallback_dns().into_iter().filter(|f| !upstream.contains(f)).collect();
        ask(upstream);
        let mut second = Some(fallback);
        let mut poor: Option<Vec<u8>> = None;
        let deadline = tokio::time::Instant::now() + Duration::from_millis(3500);
        let retry_at = tokio::time::Instant::now() + Duration::from_millis(1200);
        loop {
            let wait = if second.is_some() { retry_at } else { deadline };
            match tokio::time::timeout_at(wait, rx.recv()).await {
                Ok(Some(resp)) => {
                    let good = Message::from_vec(&resp)
                        .map(|m| matches!(m.response_code(), ResponseCode::NoError | ResponseCode::NXDomain))
                        .unwrap_or(false);
                    if good {
                        return Some(resp);
                    }
                    poor.get_or_insert(resp);
                }
                Ok(None) => {}
                Err(_) => match second.take() {
                    Some(f) if !f.is_empty() => ask(f),
                    Some(_) => {}
                    None => return poor,
                },
            }
            if tokio::time::Instant::now() >= deadline {
                return poor;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::firewall::NoopFirewall;
    use hickory_proto::op::Query;
    use hickory_proto::rr::{Name, RecordType};
    use std::str::FromStr;

    fn cfg() -> ExamConfig {
        serde_json::from_str(include_str!("../../testlock-core/tests/fixtures/config_paper.json")).unwrap()
    }

    #[test]
    fn decisions() {
        let c = cfg();
        assert_eq!(decide(&c, "poliformat.upv.es."), Decision::Forward);
        assert_eq!(decide(&c, "abc.supabase.co."), Decision::Forward);
        assert_eq!(decide(&c, "chatgpt.com."), Decision::Refuse { report: true, verdict: HostVerdict::Ai });
        assert_eq!(decide(&c, "wpad."), Decision::Refuse { report: false, verdict: HostVerdict::NotAllowed });
    }

    #[tokio::test]
    async fn refuses_with_nxdomain_and_reports() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let s2 = seen.clone();
        let proxy = DnsProxy::new(
            Arc::new(RwLock::new(Some(cfg()))),
            Arc::new(NoopFirewall),
            Arc::new(RwLock::new(vec![])),
            Arc::new(move |name, v| s2.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((name, v))),
        );
        let mut q = Message::new();
        q.set_id(42).set_recursion_desired(true);
        q.add_query(Query::query(Name::from_str("www.chatgpt.com.").unwrap(), RecordType::A));
        let resp = proxy.handle(&q.to_vec().unwrap()).await.unwrap();
        let r = Message::from_vec(&resp).unwrap();
        assert_eq!(r.id(), 42);
        assert_eq!(r.response_code(), ResponseCode::NXDomain);
        // Segundo intento inmediato: no se repite el aviso
        proxy.handle(&q.to_vec().unwrap()).await.unwrap();
        let seen = seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, "www.chatgpt.com");
        assert_eq!(seen[0].1, HostVerdict::Ai);
    }
}
