//! Núcleo compartido de TestLock (sin dependencias del sistema operativo).
//!
//! - [`chain`]: cadena de hashes de eventos (idéntica a `supabase/functions/_shared/protocol.ts`).
//! - [`config`]: configuración del examen firmada con Ed25519 y decisiones de red/apps.
//! - [`queue`]: cola local en SQLite que sobrevive a cortes de red y reinicios.
//! - [`receipt`]: verificación de justificantes de entrega.

pub mod chain;
pub mod config;
pub mod queue;
pub mod receipt;

pub use chain::{Chain, WireEvent};
pub use config::{ExamConfig, SignedConfig};
