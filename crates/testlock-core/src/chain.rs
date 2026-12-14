//! Cadena de eventos: cada evento incluye el hash del anterior, así el servidor
//! detecta huecos, reordenaciones o ediciones del registro local.

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Evento tal como viaja al servidor. `payload` es JSON ya serializado: se encadena el texto exacto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireEvent {
    pub seq: u64,
    pub occurred_at: String,
    pub kind: String,
    pub payload: String,
    pub hash: String,
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

/// Hash inicial de la cadena de una sesión.
pub fn genesis_hash(session_id: &str) -> String {
    sha256_hex(format!("testlock:genesis:{session_id}").as_bytes())
}

/// `sha256(prev \n seq \n occurred_at \n kind \n payload)`.
pub fn event_hash(prev: &str, seq: u64, occurred_at: &str, kind: &str, payload: &str) -> String {
    let mut h = Sha256::new();
    h.update(prev.as_bytes());
    h.update(b"\n");
    h.update(seq.to_string().as_bytes());
    h.update(b"\n");
    h.update(occurred_at.as_bytes());
    h.update(b"\n");
    h.update(kind.as_bytes());
    h.update(b"\n");
    h.update(payload.as_bytes());
    hex::encode(h.finalize())
}

/// Formato de hora común: RFC 3339 UTC con milisegundos.
pub fn format_time(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chain {
    pub last_seq: u64,
    pub last_hash: String,
}

impl Chain {
    pub fn new(session_id: &str) -> Self {
        Self { last_seq: 0, last_hash: genesis_hash(session_id) }
    }

    pub fn resume(last_seq: u64, last_hash: String) -> Self {
        Self { last_seq, last_hash }
    }

    /// Añade un evento y devuelve su forma de envío.
    pub fn append(&mut self, at: DateTime<Utc>, kind: &str, payload: &serde_json::Value) -> WireEvent {
        let payload = serde_json::to_string(payload).expect("JSON serializable");
        let seq = self.last_seq + 1;
        let occurred_at = format_time(at);
        let hash = event_hash(&self.last_hash, seq, &occurred_at, kind, &payload);
        self.last_seq = seq;
        self.last_hash = hash.clone();
        WireEvent { seq, occurred_at, kind: kind.to_string(), payload, hash }
    }

    /// Comprueba una secuencia de eventos a partir de este estado (usado en pruebas y en el panel).
    pub fn verify(&self, events: &[WireEvent]) -> Result<Chain, String> {
        let mut c = self.clone();
        for e in events {
            if e.seq != c.last_seq + 1 {
                return Err(format!("hueco: se esperaba {} y llegó {}", c.last_seq + 1, e.seq));
            }
            let h = event_hash(&c.last_hash, e.seq, &e.occurred_at, &e.kind, &e.payload);
            if h != e.hash {
                return Err(format!("hash incorrecto en seq {}", e.seq));
            }
            c.last_seq = e.seq;
            c.last_hash = h;
        }
        Ok(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    /// Mismo vector que `supabase/functions/tests/handlers.test.ts`.
    #[test]
    fn chain_vector() {
        let g = genesis_hash("00000000-0000-0000-0000-000000000001");
        assert_eq!(g, "e0a0b0e15d8b97f7134a0df36db58631f40ff1c6240ff5d42cd5ff6410c3e78c");
        let h = event_hash(&g, 1, "2026-12-15T09:00:00Z", "session_started", "{}");
        assert_eq!(h, "f876c54e1c8711f605ded46abaeb661aa81737c6908f793a54adef19aa1c4238");
    }

    #[test]
    fn append_and_verify() {
        let mut c = Chain::new("s1");
        let start = c.clone();
        let t = Utc.with_ymd_and_hms(2026, 12, 15, 9, 0, 0).unwrap();
        let a = c.append(t, "session_started", &serde_json::json!({}));
        let b = c.append(t, "url_visit", &serde_json::json!({"url": "https://poliformat.upv.es"}));
        assert_eq!(a.occurred_at, "2026-12-15T09:00:00.000Z");
        assert_eq!(start.verify(&[a.clone(), b.clone()]).unwrap(), c);
        let mut forged = b.clone();
        forged.payload = "{}".into();
        assert!(start.verify(&[a.clone(), forged]).is_err());
        assert!(start.verify(&[b]).is_err());
    }
}
