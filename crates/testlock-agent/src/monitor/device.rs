//! Huella del dispositivo: identifica el equipo sin guardar identificadores en claro.

use sha2::{Digest, Sha256};

/// Identificador estable de la máquina (antes de aplicar el hash).
fn machine_id() -> String {
    #[cfg(target_os = "linux")]
    {
        for f in ["/etc/machine-id", "/var/lib/dbus/machine-id"] {
            if let Ok(s) = std::fs::read_to_string(f) {
                if !s.trim().is_empty() {
                    return s.trim().to_string();
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = crate::firewall::run("ioreg", &["-rd1", "-c", "IOPlatformExpertDevice"], None) {
            if let Some(line) = out.lines().find(|l| l.contains("IOPlatformUUID")) {
                if let Some(v) = line.split('"').nth(3) {
                    return v.to_string();
                }
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};
        let hklm = winreg::RegKey::predef(HKEY_LOCAL_MACHINE);
        if let Ok(k) = hklm.open_subkey_with_flags(r"SOFTWARE\Microsoft\Cryptography", KEY_READ | KEY_WOW64_64KEY) {
            if let Ok(v) = k.get_value::<String, _>("MachineGuid") {
                return v;
            }
        }
    }
    sysinfo::System::host_name().unwrap_or_else(|| "desconocido".into())
}

/// sha256("testlock:device:" + id) en hex (64 caracteres).
pub fn fingerprint() -> String {
    hex::encode(Sha256::digest(format!("testlock:device:{}", machine_id()).as_bytes()))
}

pub fn info() -> serde_json::Value {
    serde_json::json!({
        "hostname": sysinfo::System::host_name(),
        "os_name": sysinfo::System::name(),
        "os_version": sysinfo::System::os_version(),
        "kernel": sysinfo::System::kernel_version(),
        "arch": std::env::consts::ARCH,
        "cpus": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn fingerprint_is_stable_hex() {
        let a = super::fingerprint();
        assert_eq!(a.len(), 64);
        assert_eq!(a, super::fingerprint());
    }
}
