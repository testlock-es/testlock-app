//! Rutas del agente por sistema operativo.

use std::path::PathBuf;

/// Carpeta de datos del servicio (solo escribible por administrador).
pub fn data_dir() -> PathBuf {
    if let Ok(p) = std::env::var("TESTLOCK_DATA_DIR") {
        return PathBuf::from(p);
    }
    if cfg!(target_os = "windows") {
        PathBuf::from(std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into())).join("TestLock")
    } else if cfg!(target_os = "macos") {
        PathBuf::from("/Library/Application Support/TestLock")
    } else {
        PathBuf::from("/var/lib/testlock")
    }
}

/// Carpeta compartida con la interfaz del alumno (token de IPC y puerto). Legible por usuarios.
pub fn shared_dir() -> PathBuf {
    if let Ok(p) = std::env::var("TESTLOCK_SHARED_DIR") {
        return PathBuf::from(p);
    }
    if cfg!(target_os = "windows") {
        data_dir().join("shared")
    } else if cfg!(target_os = "macos") {
        PathBuf::from("/Users/Shared/TestLock")
    } else {
        PathBuf::from("/run/testlock")
    }
}

pub fn journal_path() -> PathBuf {
    data_dir().join("journal.db")
}

pub const IPC_PORT: u16 = 47811;
pub const DNS_PORT: u16 = 47853;
