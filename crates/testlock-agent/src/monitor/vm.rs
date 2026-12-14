//! Detección de máquina virtual. Devuelve indicios; el servidor decide si alerta o bloquea.
//!
//! Ojo: en Windows 11 con seguridad basada en virtualización (VBS/Hyper-V) el bit de hipervisor
//! de la CPU está activo en equipos reales, así que "Microsoft Hv" por sí solo no cuenta.

const VM_MARKERS: &[&str] = &[
    "virtualbox", "vbox", "vmware", "qemu", "kvm", "xen", "parallels", "bochs", "bhyve", "utm", "virtual machine",
];

fn has_marker(s: &str) -> Option<&'static str> {
    let l = s.to_ascii_lowercase();
    VM_MARKERS.iter().copied().find(|m| l.contains(m))
}

pub fn detect() -> Vec<String> {
    let mut out = Vec::new();

    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        let cpuid = raw_cpuid::CpuId::new();
        if let Some(hv) = cpuid.get_hypervisor_info() {
            let vendor = format!("{:?}", hv.identify());
            // Microsoft Hv aparece en Windows con VBS aunque sea un equipo físico.
            if !vendor.contains("HyperV") && !vendor.contains("Microsoft") {
                out.push(format!("cpuid:{vendor}"));
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        for f in ["sys_vendor", "product_name", "board_vendor", "bios_vendor"] {
            if let Ok(s) = std::fs::read_to_string(format!("/sys/class/dmi/id/{f}")) {
                if let Some(m) = has_marker(&s) {
                    out.push(format!("dmi:{f}:{m}"));
                }
            }
        }
        if std::path::Path::new("/.dockerenv").exists() {
            out.push("container:docker".into());
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(v) = crate::firewall::run("sysctl", &["-n", "kern.hv_vmm_present"], None) {
            if v.trim() == "1" {
                out.push("sysctl:kern.hv_vmm_present".into());
            }
        }
        if let Ok(v) = crate::firewall::run("sysctl", &["-n", "hw.model"], None) {
            if let Some(m) = has_marker(&v) {
                out.push(format!("hw.model:{m}"));
            }
            if v.trim().starts_with("VirtualMac") {
                out.push("hw.model:VirtualMac".into());
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        let hklm = winreg::RegKey::predef(HKEY_LOCAL_MACHINE);
        if let Ok(k) = hklm.open_subkey(r"HARDWARE\DESCRIPTION\System\BIOS") {
            for v in ["SystemManufacturer", "SystemProductName", "BIOSVendor", "BaseBoardManufacturer"] {
                if let Ok(s) = k.get_value::<String, _>(v) {
                    if let Some(m) = has_marker(&s) {
                        out.push(format!("bios:{v}:{m}"));
                    }
                }
            }
        }
        for svc in ["VBoxService", "VBoxGuest", "vmtools", "vm3dservice", "vmci", "prl_tools", "qemu-ga"] {
            if hklm.open_subkey(format!(r"SYSTEM\CurrentControlSet\Services\{svc}")).is_ok() {
                out.push(format!("service:{svc}"));
            }
        }
    }

    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn markers() {
        assert_eq!(super::has_marker("innotek GmbH VirtualBox"), Some("virtualbox"));
        assert_eq!(super::has_marker("Dell Inc."), None);
    }
}
