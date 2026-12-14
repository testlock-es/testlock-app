//! Justificante de entrega firmado por el servidor.

use serde::{Deserialize, Serialize};

use crate::config::{ConfigError, TrustedKeys};

/// Archivo que el alumno adjunta en PoliformaT junto a su entrega.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptFile {
    pub receipt_text: String,
    pub signature: String,
    pub key_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptEntry {
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainHead {
    pub seq: u64,
    pub hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Receipt {
    #[serde(rename = "type")]
    pub kind: String,
    pub v: u32,
    pub receipt_id: String,
    pub exam_id: String,
    pub exam_title: String,
    pub session_id: String,
    pub student_name: String,
    pub issued_at: String,
    pub chain: ChainHead,
    pub files: Vec<ReceiptEntry>,
}

impl ReceiptFile {
    pub fn verify(&self, keys: &TrustedKeys) -> Result<Receipt, ConfigError> {
        keys.verify(&self.key_id, &self.receipt_text, &self.signature)?;
        Ok(serde_json::from_str(&self.receipt_text)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::{key, trusted};
    use base64::{engine::general_purpose::STANDARD as B64, Engine};
    use ed25519_dalek::Signer;

    #[test]
    fn verify_receipt() {
        let k = key();
        let text = r#"{"type":"testlock-receipt","v":1,"receipt_id":"r","exam_id":"e","exam_title":"t","session_id":"s","student_name":"Lucía Pérez","issued_at":"2026-12-15T10:00:00.000Z","chain":{"seq":3,"hash":"h"},"files":[{"name":"p.pdf","size":3,"sha256":"aa"}]}"#;
        let f = ReceiptFile {
            receipt_text: text.into(),
            signature: B64.encode(k.sign(text.as_bytes()).to_bytes()),
            key_id: "k1".into(),
        };
        let r = f.verify(&trusted(&k)).unwrap();
        assert_eq!(r.files[0].name, "p.pdf");
        let mut bad = f.clone();
        bad.receipt_text = bad.receipt_text.replace("p.pdf", "q.pdf");
        assert!(bad.verify(&trusted(&k)).is_err());
    }
}
