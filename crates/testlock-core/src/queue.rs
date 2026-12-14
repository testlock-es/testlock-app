//! Diario local en SQLite: guarda cada evento antes de enviarlo, junto con el estado de la cadena.
//! Si se corta la red o se reinicia el portátil, nada se pierde y la cadena continúa.

use std::path::Path;

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};

use crate::chain::{Chain, WireEvent};

#[derive(Debug, thiserror::Error)]
pub enum QueueError {
    #[error("base de datos local: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("datos locales ilegibles: {0}")]
    Json(#[from] serde_json::Error),
    #[error("no hay ninguna sesión de examen activa")]
    NoSession,
}

pub struct Journal {
    db: Connection,
}

const CHAIN_KEY: &str = "chain";

impl Journal {
    pub fn open(path: &Path) -> Result<Self, QueueError> {
        let db = Connection::open(path)?;
        Self::init(db)
    }

    pub fn in_memory() -> Result<Self, QueueError> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(db: Connection) -> Result<Self, QueueError> {
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS events (
               seq INTEGER PRIMARY KEY,
               occurred_at TEXT NOT NULL,
               kind TEXT NOT NULL,
               payload TEXT NOT NULL,
               hash TEXT NOT NULL,
               sent INTEGER NOT NULL DEFAULT 0
             );",
        )?;
        Ok(Self { db })
    }

    pub fn set_meta<T: Serialize>(&self, key: &str, value: &T) -> Result<(), QueueError> {
        self.db.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, serde_json::to_string(value)?],
        )?;
        Ok(())
    }

    pub fn get_meta<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>, QueueError> {
        let v: Option<String> =
            self.db.query_row("SELECT value FROM meta WHERE key = ?1", params![key], |r| r.get(0)).optional()?;
        Ok(match v {
            Some(s) => Some(serde_json::from_str(&s)?),
            None => None,
        })
    }

    pub fn delete_meta(&self, key: &str) -> Result<(), QueueError> {
        self.db.execute("DELETE FROM meta WHERE key = ?1", params![key])?;
        Ok(())
    }

    /// Empieza una sesión nueva (o reanuda la que diga el servidor) y borra eventos antiguos.
    pub fn start_session(&mut self, chain: &Chain) -> Result<(), QueueError> {
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM events", [])?;
        tx.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![CHAIN_KEY, serde_json::to_string(chain)?],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn chain(&self) -> Result<Chain, QueueError> {
        self.get_meta(CHAIN_KEY)?.ok_or(QueueError::NoSession)
    }

    /// Registra un evento: lo encadena y lo guarda de forma atómica.
    pub fn record(&mut self, at: DateTime<Utc>, kind: &str, payload: &serde_json::Value) -> Result<WireEvent, QueueError> {
        let mut chain = self.chain()?;
        let ev = chain.append(at, kind, payload);
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO events (seq, occurred_at, kind, payload, hash) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![ev.seq as i64, ev.occurred_at, ev.kind, ev.payload, ev.hash],
        )?;
        tx.execute(
            "UPDATE meta SET value = ?2 WHERE key = ?1",
            params![CHAIN_KEY, serde_json::to_string(&chain)?],
        )?;
        tx.commit()?;
        Ok(ev)
    }

    /// Eventos pendientes de envío, en orden.
    pub fn pending(&self, limit: usize) -> Result<Vec<WireEvent>, QueueError> {
        let mut st = self.db.prepare(
            "SELECT seq, occurred_at, kind, payload, hash FROM events WHERE sent = 0 ORDER BY seq LIMIT ?1",
        )?;
        let rows = st.query_map(params![limit as i64], row_to_event)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn pending_count(&self) -> Result<u64, QueueError> {
        Ok(self.db.query_row("SELECT COUNT(*) FROM events WHERE sent = 0", [], |r| r.get::<_, i64>(0))? as u64)
    }

    /// El servidor confirmó hasta `seq` incluido.
    pub fn ack_up_to(&self, seq: u64) -> Result<(), QueueError> {
        self.db.execute("UPDATE events SET sent = 1 WHERE seq <= ?1", params![seq as i64])?;
        Ok(())
    }

    /// El servidor pide reenviar desde `seq` (por ejemplo, tras perder una respuesta).
    pub fn resend_from(&self, seq: u64) -> Result<(), QueueError> {
        self.db.execute("UPDATE events SET sent = 0 WHERE seq >= ?1", params![seq as i64])?;
        Ok(())
    }

    /// Todos los eventos de la sesión (para el archivo de registro que entrega el alumno).
    pub fn all_events(&self) -> Result<Vec<WireEvent>, QueueError> {
        let mut st = self.db.prepare("SELECT seq, occurred_at, kind, payload, hash FROM events ORDER BY seq")?;
        let rows = st.query_map([], row_to_event)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

fn row_to_event(r: &rusqlite::Row<'_>) -> rusqlite::Result<WireEvent> {
    Ok(WireEvent {
        seq: r.get::<_, i64>(0)? as u64,
        occurred_at: r.get(1)?,
        kind: r.get(2)?,
        payload: r.get(3)?,
        hash: r.get(4)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn record_ack_resend_and_persist() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal.db");
        let start = Chain::new("s1");
        {
            let mut j = Journal::open(&path).unwrap();
            j.start_session(&start).unwrap();
            for i in 0..5 {
                j.record(Utc::now(), "focus_change", &json!({ "i": i })).unwrap();
            }
            assert_eq!(j.pending(10).unwrap().len(), 5);
            j.ack_up_to(3).unwrap();
            assert_eq!(j.pending(10).unwrap().first().unwrap().seq, 4);
        }
        // Reinicio del agente: la cadena continúa
        let mut j = Journal::open(&path).unwrap();
        let e = j.record(Utc::now(), "session_finished", &json!({})).unwrap();
        assert_eq!(e.seq, 6);
        j.resend_from(2).unwrap();
        assert_eq!(j.pending_count().unwrap(), 5);
        let all = j.all_events().unwrap();
        assert_eq!(start.verify(&all).unwrap(), j.chain().unwrap());
    }

    #[test]
    fn no_session() {
        let mut j = Journal::in_memory().unwrap();
        assert!(matches!(j.record(Utc::now(), "x", &json!({})), Err(QueueError::NoSession)));
    }
}
