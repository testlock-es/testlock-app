//! Configuración del examen firmada por el servidor (ver `supabase/functions/_shared/config.ts`).

use std::collections::HashMap;

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use chrono::{DateTime, Utc};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Poliformat,
    Paper,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Windows,
    Macos,
    Linux,
}

impl Platform {
    pub fn current() -> Platform {
        if cfg!(target_os = "windows") {
            Platform::Windows
        } else if cfg!(target_os = "macos") {
            Platform::Macos
        } else {
            Platform::Linux
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Platform::Windows => "windows",
            Platform::Macos => "macos",
            Platform::Linux => "linux",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Policy {
    Block,
    Alert,
    Allow,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Network {
    pub allowed_domains: Vec<String>,
    pub blocked_domains: Vec<String>,
    pub infrastructure_domains: Vec<String>,
    pub allow_ai: bool,
    pub ai_domains: Vec<String>,
    pub allowed_ai_domains: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppKind {
    Ai,
    Remote,
    Recorder,
    Vpn,
    Teacher,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForbiddenApp {
    pub name: String,
    pub platform: Option<Platform>,
    pub kind: AppKind,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppsMode {
    Allowlist,
    Denylist,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Apps {
    pub mode: AppsMode,
    pub allowed: Vec<String>,
    pub forbidden: Vec<ForbiddenApp>,
    pub kill_forbidden: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Files {
    pub enforce: bool,
    pub exam_folder_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubmissionSelectors {
    pub url_patterns: Vec<String>,
    pub file_inputs: String,
    pub submit_buttons: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Browser {
    pub kiosk: bool,
    pub start_url: String,
    pub allow_clipboard: bool,
    pub allow_downloads: bool,
    pub submission: SubmissionSelectors,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Detection {
    pub vm: Policy,
    pub multi_monitor: Policy,
    pub apple_intelligence: Policy,
    /// Varios escritorios virtuales (Windows), espacios (macOS) o áreas de trabajo (Linux).
    #[serde(default = "default_alert")]
    pub multi_desktop: Policy,
}

fn default_alert() -> Policy {
    Policy::Alert
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Thresholds {
    pub focus_changes_per_5min: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExamConfig {
    pub schema: u32,
    pub exam_id: String,
    pub version: u32,
    pub issued_at: DateTime<Utc>,
    pub title: String,
    pub mode: Mode,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    pub late_join_minutes: u32,
    pub heartbeat_seconds: u32,
    pub network: Network,
    pub apps: Apps,
    pub files: Files,
    pub browser: Browser,
    pub detection: Detection,
    pub thresholds: Thresholds,
}

/// Configuración tal como llega del servidor: texto exacto + firma.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedConfig {
    pub text: String,
    pub signature: String,
    pub key_id: String,
    pub version: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("clave desconocida: {0}")]
    UnknownKey(String),
    #[error("clave pública no válida")]
    BadKey,
    #[error("firma no válida")]
    BadSignature,
    #[error("configuración ilegible: {0}")]
    Parse(#[from] serde_json::Error),
    #[error("la versión firmada ({signed}) no coincide con la anunciada ({announced})")]
    VersionMismatch { signed: u32, announced: u32 },
    #[error("esquema de configuración no soportado: {0}")]
    Schema(u32),
}

/// Claves públicas de confianza (key_id -> clave raw de 32 bytes en base64), compiladas en el agente.
#[derive(Debug, Clone, Default)]
pub struct TrustedKeys(HashMap<String, String>);

impl TrustedKeys {
    pub fn new() -> Self {
        Self(HashMap::new())
    }
    pub fn with(mut self, key_id: &str, public_b64: &str) -> Self {
        self.0.insert(key_id.to_string(), public_b64.to_string());
        self
    }

    pub fn verify(&self, key_id: &str, text: &str, signature_b64: &str) -> Result<(), ConfigError> {
        let pk = self.0.get(key_id).ok_or_else(|| ConfigError::UnknownKey(key_id.to_string()))?;
        let raw: [u8; 32] = B64.decode(pk).map_err(|_| ConfigError::BadKey)?.try_into().map_err(|_| ConfigError::BadKey)?;
        let key = VerifyingKey::from_bytes(&raw).map_err(|_| ConfigError::BadKey)?;
        let sig: [u8; 64] =
            B64.decode(signature_b64).map_err(|_| ConfigError::BadSignature)?.try_into().map_err(|_| ConfigError::BadSignature)?;
        key.verify(text.as_bytes(), &Signature::from_bytes(&sig)).map_err(|_| ConfigError::BadSignature)
    }
}

impl SignedConfig {
    pub fn verify(&self, keys: &TrustedKeys) -> Result<ExamConfig, ConfigError> {
        keys.verify(&self.key_id, &self.text, &self.signature)?;
        let cfg: ExamConfig = serde_json::from_str(&self.text)?;
        if cfg.schema != 1 {
            return Err(ConfigError::Schema(cfg.schema));
        }
        if cfg.version != self.version {
            return Err(ConfigError::VersionMismatch { signed: cfg.version, announced: self.version });
        }
        Ok(cfg)
    }
}

/// Nombre de programa sin mayúsculas ni extensión: "Discord.exe" → "discord".
pub fn app_stem(name: &str) -> String {
    let n = name.trim().to_lowercase();
    for ext in [".exe", ".app"] {
        if let Some(s) = n.strip_suffix(ext) {
            return s.trim().to_string();
        }
    }
    n
}

/// Coletillas de variantes y ayudantes del mismo programa: DiscordPTB, "ollama app", Teams_helper…
const APP_VARIANTS: &[&str] = &["ptb", "canary", "beta", "dev", "development", "insiders", "helper", "app", "x64", "64"];

/// ¿El proceso `process` es el programa `pattern`? Sin distinguir mayúsculas ni extensión, y
/// también sus variantes: "discord" casa con Discord.exe, DiscordPTB.exe y Discord Canary;
/// "ollama.exe" con "ollama app.exe". "word" no casa con "wordpad".
pub fn app_name_matches(process: &str, pattern: &str) -> bool {
    let p = app_stem(process);
    let t = app_stem(pattern);
    if t.is_empty() {
        return false;
    }
    if p == t {
        return true;
    }
    let Some(rest) = p.strip_prefix(&t) else { return false };
    let first = rest.chars().next().unwrap_or(' ');
    if !first.is_alphanumeric() {
        return true;
    }
    APP_VARIANTS.contains(&rest)
}

/// "upv.es" casa con upv.es y subdominios; "*.upv.es" solo con subdominios.
pub fn domain_matches(host: &str, pattern: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    let p = pattern.to_ascii_lowercase();
    if let Some(base) = p.strip_prefix("*.") {
        return h.ends_with(&format!(".{base}"));
    }
    h == p || h.ends_with(&format!(".{p}"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostVerdict {
    Infrastructure,
    Allowed,
    AiAllowed,
    Blocked,
    Ai,
    NotAllowed,
}

impl HostVerdict {
    pub fn allowed(self) -> bool {
        matches!(self, HostVerdict::Infrastructure | HostVerdict::Allowed | HostVerdict::AiAllowed)
    }
    pub fn is_ai(self) -> bool {
        matches!(self, HostVerdict::Ai | HostVerdict::AiAllowed)
    }
}

impl ExamConfig {
    /// Mismo orden que `isHostAllowed` en el servidor.
    pub fn host_verdict(&self, host: &str) -> HostVerdict {
        let n = &self.network;
        let any = |list: &Vec<String>| list.iter().any(|p| domain_matches(host, p));
        if any(&n.infrastructure_domains) {
            return HostVerdict::Infrastructure;
        }
        if any(&n.blocked_domains) {
            return HostVerdict::Blocked;
        }
        if any(&n.allowed_ai_domains) {
            return HostVerdict::AiAllowed;
        }
        if any(&n.ai_domains) {
            return if n.allow_ai { HostVerdict::AiAllowed } else { HostVerdict::Ai };
        }
        if any(&n.allowed_domains) {
            return HostVerdict::Allowed;
        }
        HostVerdict::NotAllowed
    }

    pub fn url_verdict(&self, url: &str) -> HostVerdict {
        match host_of(url) {
            Some(h) => self.host_verdict(&h),
            None => HostVerdict::NotAllowed,
        }
    }

    /// Dominios que el cortafuegos debe dejar pasar (sin comodín: se resuelven por DNS).
    pub fn firewall_domains(&self) -> Vec<String> {
        let n = &self.network;
        let mut out: Vec<String> = n.infrastructure_domains.clone();
        out.extend(n.allowed_domains.iter().cloned());
        if n.allow_ai {
            out.extend(n.ai_domains.iter().cloned());
        }
        out.extend(n.allowed_ai_domains.iter().cloned());
        out.retain(|d| !n.blocked_domains.iter().any(|b| domain_matches(d.trim_start_matches("*."), b)));
        out.sort();
        out.dedup();
        out
    }

    /// ¿Este proceso está prohibido en esta plataforma? Ver [`app_name_matches`].
    pub fn forbidden_app(&self, process_name: &str, platform: Platform) -> Option<&ForbiddenApp> {
        self.apps
            .forbidden
            .iter()
            .find(|f| app_name_matches(process_name, &f.name) && f.platform.map_or(true, |p| p == platform))
    }

    pub fn app_allowed(&self, process_name: &str) -> bool {
        self.apps.allowed.iter().any(|a| app_name_matches(process_name, a))
    }

    /// Fin efectivo con minutos extra concedidos al alumno.
    pub fn effective_end(&self, extra_minutes: u32) -> DateTime<Utc> {
        self.ends_at + chrono::Duration::minutes(extra_minutes as i64)
    }
}

/// Host de una URL http(s), sin depender de un parser completo.
pub fn host_of(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    let host = if host.starts_with('[') {
        host.split(']').next()?.trim_start_matches('[')
    } else {
        host.split(':').next()?
    };
    if host.is_empty() {
        None
    } else {
        Some(host.to_ascii_lowercase())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    pub fn sample_json() -> serde_json::Value {
        serde_json::json!({
            "schema": 1, "exam_id": "exam-1", "version": 2, "issued_at": "2026-12-15T08:00:00.000Z",
            "title": "Parcial", "mode": "poliformat",
            "starts_at": "2026-12-15T09:00:00.000Z", "ends_at": "2026-12-15T11:00:00.000Z",
            "late_join_minutes": 15, "heartbeat_seconds": 10,
            "network": {
                "allowed_domains": ["poliformat.upv.es", "*.upv.es"], "blocked_domains": ["blocked.upv.es"],
                "infrastructure_domains": ["abc.supabase.co"], "allow_ai": false,
                "ai_domains": ["chatgpt.com", "claude.ai"], "allowed_ai_domains": ["claude.ai"]
            },
            "apps": {"mode": "allowlist", "allowed": ["WINWORD.EXE"], "kill_forbidden": true,
                     "forbidden": [{"name": "ChatGPT.exe", "platform": "windows", "kind": "ai", "label": "ChatGPT"},
                                   {"name": "anydesk", "platform": null, "kind": "remote", "label": null}]},
            "files": {"enforce": false, "exam_folder_name": "TestLock Examen"},
            "browser": {"kiosk": true, "start_url": "https://poliformat.upv.es/portal", "allow_clipboard": false,
                        "allow_downloads": false,
                        "submission": {"url_patterns": ["/portal/site/"], "file_inputs": "input[type=file]", "submit_buttons": ["#post"]}},
            "detection": {"vm": "block", "multi_monitor": "alert", "apple_intelligence": "alert"},
            "thresholds": {"focus_changes_per_5min": 20},
            "future_field": "ignored"
        })
    }

    pub fn signed(key: &SigningKey) -> SignedConfig {
        let text = serde_json::to_string(&sample_json()).unwrap();
        let sig = key.sign(text.as_bytes());
        SignedConfig { text, signature: B64.encode(sig.to_bytes()), key_id: "k1".into(), version: 2 }
    }

    pub fn key() -> SigningKey {
        SigningKey::from_bytes(&[7u8; 32])
    }

    pub fn trusted(key: &SigningKey) -> TrustedKeys {
        TrustedKeys::new().with("k1", &B64.encode(key.verifying_key().to_bytes()))
    }

    #[test]
    fn verifies_and_parses() {
        let k = key();
        let cfg = signed(&k).verify(&trusted(&k)).unwrap();
        assert_eq!(cfg.mode, Mode::Poliformat);
        assert_eq!(cfg.apps.forbidden.len(), 2);
    }

    #[test]
    fn rejects_tampering() {
        let k = key();
        let mut s = signed(&k);
        s.text = s.text.replace("\"allow_ai\":false", "\"allow_ai\":true");
        assert!(matches!(s.verify(&trusted(&k)), Err(ConfigError::BadSignature)));
        let mut s = signed(&k);
        s.key_id = "k9".into();
        assert!(matches!(s.verify(&trusted(&k)), Err(ConfigError::UnknownKey(_))));
        let mut s = signed(&k);
        s.version = 3;
        assert!(matches!(s.verify(&trusted(&k)), Err(ConfigError::VersionMismatch { .. })));
        let other = SigningKey::from_bytes(&[8u8; 32]);
        assert!(signed(&other).verify(&trusted(&k)).is_err());
    }

    #[test]
    fn host_rules() {
        let k = key();
        let cfg = signed(&k).verify(&trusted(&k)).unwrap();
        assert_eq!(cfg.host_verdict("abc.supabase.co"), HostVerdict::Infrastructure);
        assert_eq!(cfg.host_verdict("poliformat.upv.es"), HostVerdict::Allowed);
        assert_eq!(cfg.host_verdict("intranet.upv.es"), HostVerdict::Allowed);
        assert_eq!(cfg.host_verdict("blocked.upv.es"), HostVerdict::Blocked);
        assert_eq!(cfg.host_verdict("www.chatgpt.com"), HostVerdict::Ai);
        assert_eq!(cfg.host_verdict("claude.ai"), HostVerdict::AiAllowed);
        assert_eq!(cfg.host_verdict("google.com"), HostVerdict::NotAllowed);
        assert_eq!(cfg.url_verdict("https://user@poliformat.upv.es:443/portal?x=1"), HostVerdict::Allowed);
        assert_eq!(cfg.url_verdict("file:///etc/passwd"), HostVerdict::NotAllowed);
        assert!(cfg.firewall_domains().contains(&"claude.ai".to_string()));
        assert!(!cfg.firewall_domains().contains(&"chatgpt.com".to_string()));
    }

    #[test]
    fn apps() {
        let k = key();
        let cfg = signed(&k).verify(&trusted(&k)).unwrap();
        assert!(cfg.forbidden_app("chatgpt.EXE", Platform::Windows).is_some());
        assert!(cfg.forbidden_app("ChatGPT.exe", Platform::Macos).is_none());
        assert!(cfg.forbidden_app("AnyDesk", Platform::Linux).is_some());
        assert!(cfg.app_allowed("winword.exe"));
    }

    #[test]
    fn app_names_and_variants() {
        assert!(app_name_matches("Discord.exe", "discord"));
        assert!(app_name_matches("DiscordPTB.exe", "discord"));
        assert!(app_name_matches("DiscordCanary.exe", "Discord.exe"));
        assert!(app_name_matches("Discord Helper (Renderer)", "Discord"));
        assert!(app_name_matches("ollama app.exe", "ollama.exe"));
        assert!(app_name_matches("ollama", "ollama.exe"));
        assert!(!app_name_matches("wordpad.exe", "word"));
        assert!(!app_name_matches("codex.exe", "code"));
        assert!(!app_name_matches("anything.exe", ""));
    }
}
