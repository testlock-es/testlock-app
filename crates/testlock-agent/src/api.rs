//! Cliente HTTP de las Edge Functions de Supabase.

use std::time::Duration;

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use testlock_core::{SignedConfig, WireEvent};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerInfo {
    /// https://<proyecto>.supabase.co
    pub base_url: String,
    /// Clave pública "anon" (necesaria para la pasarela de funciones).
    pub anon_key: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("sin conexión con el servidor: {0}")]
    Network(String),
    #[error("{code}: {message}")]
    Server { status: u16, code: String, message: String, body: serde_json::Value },
}

impl ApiError {
    pub fn expected_seq(&self) -> Option<u64> {
        match self {
            ApiError::Server { body, .. } => body.get("expected_seq").and_then(|v| v.as_u64()),
            _ => None,
        }
    }
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct IngestResponse {
    pub accepted: u64,
    pub last_seq: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[allow(dead_code)]
pub struct HeartbeatResponse {
    pub server_time: String,
    pub ends_at: String,
    pub extra_minutes: u32,
    pub command: Option<String>,
    pub config: Option<SignedConfig>,
    pub server_last_seq: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReceiptResponse {
    pub receipt_text: String,
    pub signature: String,
    pub key_id: String,
}

pub struct Api {
    http: reqwest::Client,
    server: ServerInfo,
    token: String,
}

impl Api {
    pub fn new(server: ServerInfo, token: String) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .connect_timeout(Duration::from_secs(8))
            .user_agent(concat!("testlock-agent/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("cliente HTTP");
        Self { http, server, token }
    }

    async fn post<B: Serialize, R: DeserializeOwned>(&self, function: &str, body: &B) -> Result<R, ApiError> {
        let url = format!("{}/functions/v1/{}", self.server.base_url.trim_end_matches('/'), function);
        let res = self
            .http
            .post(url)
            .header("apikey", &self.server.anon_key)
            .header("Authorization", format!("Bearer {}", self.server.anon_key))
            .header("X-TestLock-Session", &self.token)
            .json(body)
            .send()
            .await
            .map_err(|e| ApiError::Network(e.to_string()))?;
        let status = res.status().as_u16();
        let value: serde_json::Value = res.json().await.map_err(|e| ApiError::Network(e.to_string()))?;
        if status >= 400 {
            return Err(ApiError::Server {
                status,
                code: value.get("error").and_then(|v| v.as_str()).unwrap_or("error").to_string(),
                message: value.get("message").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                body: value,
            });
        }
        serde_json::from_value(value).map_err(|e| ApiError::Network(format!("respuesta inesperada: {e}")))
    }

    pub async fn ingest(&self, events: &[WireEvent]) -> Result<IngestResponse, ApiError> {
        self.post("ingest-events", &serde_json::json!({ "events": events })).await
    }

    pub async fn heartbeat(&self, applied_config_version: u32, last_seq: u64) -> Result<HeartbeatResponse, ApiError> {
        self.post(
            "heartbeat",
            &serde_json::json!({ "applied_config_version": applied_config_version, "last_seq": last_seq }),
        )
        .await
    }

    pub async fn receipt(&self, files: &serde_json::Value) -> Result<ReceiptResponse, ApiError> {
        self.post("issue-receipt", &serde_json::json!({ "files": files })).await
    }

    /// Sello firmado del final de la cadena (para la copia del registro).
    pub async fn log_seal(&self, seq: u64, hash: &str) -> Result<ReceiptResponse, ApiError> {
        self.post("issue-receipt", &serde_json::json!({ "purpose": "log", "chain": { "seq": seq, "hash": hash } })).await
    }
}
