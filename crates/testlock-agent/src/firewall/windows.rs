//! Windows: Windows Filtering Platform (WFP) con una sesión dinámica.
//!
//! Con FWPM_SESSION_FLAG_DYNAMIC, Windows borra todos los filtros en cuanto el proceso del agente
//! termina (por cierre, fallo o desinstalación): nunca se queda un alumno sin internet por error.
//! El DNS de cada interfaz se apunta a 127.0.0.1 (proxy del agente) y se restaura al terminar.

use std::net::IpAddr;
use std::sync::Mutex;
use std::time::Duration;

use windows::core::{GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::WindowsFilteringPlatform::*;
use windows::Win32::System::Rpc::RPC_C_AUTHN_WINNT;

use super::{fallback_dns, run, Firewall};

/// Subcapa propia de TestLock (GUID fijo).
const SUBLAYER_KEY: GUID = GUID::from_u128(0x7e57_10c4_0000_4a1b_9d3e_5c2b_1a0f_0001);

struct Engine {
    handle: HANDLE,
    /// Filtros de IP permitidas añadidos dinámicamente.
    allow_filters: Vec<u64>,
    /// IP que ya tienen regla: cada respuesta DNS repetía las mismas y el cortafuegos se llenaba de
    /// reglas duplicadas, lo que hacía cada conexión más lenta.
    allowed: std::collections::HashSet<IpAddr>,
}

unsafe impl Send for Engine {}

pub struct WfpFirewall {
    engine: Mutex<Option<Engine>>,
    saved_dns: Mutex<Vec<(String, String)>>,
}

impl WfpFirewall {
    pub fn new() -> Self {
        Self { engine: Mutex::new(None), saved_dns: Mutex::new(Vec::new()) }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn check(code: u32, what: &str) -> anyhow::Result<()> {
    if code == 0 {
        Ok(())
    } else {
        anyhow::bail!("WFP {what}: error 0x{code:08x}")
    }
}

unsafe fn add_filter(
    engine: HANDLE,
    layer: GUID,
    name: &str,
    weight: u8,
    action: FWP_ACTION_TYPE,
    conditions: &mut [FWPM_FILTER_CONDITION0],
) -> anyhow::Result<u64> {
    let mut wname = wide(name);
    let mut filter = FWPM_FILTER0::default();
    filter.displayData.name = PWSTR(wname.as_mut_ptr());
    filter.layerKey = layer;
    filter.subLayerKey = SUBLAYER_KEY;
    filter.weight.r#type = FWP_UINT8;
    filter.weight.Anonymous.uint8 = weight;
    filter.action.r#type = action;
    filter.numFilterConditions = conditions.len() as u32;
    filter.filterCondition = if conditions.is_empty() { std::ptr::null_mut() } else { conditions.as_mut_ptr() };
    let mut id = 0u64;
    check(FwpmFilterAdd0(engine, &filter, None, Some(&mut id)), name)?;
    Ok(id)
}

impl WfpFirewall {
    unsafe fn open() -> anyhow::Result<Engine> {
        let mut session = FWPM_SESSION0::default();
        session.flags = FWPM_SESSION_FLAG_DYNAMIC;
        let mut handle = HANDLE::default();
        check(
            FwpmEngineOpen0(PCWSTR::null(), RPC_C_AUTHN_WINNT, None, Some(&session), &mut handle),
            "abrir motor",
        )?;

        let mut name = wide("TestLock");
        let mut sublayer = FWPM_SUBLAYER0::default();
        sublayer.subLayerKey = SUBLAYER_KEY;
        sublayer.displayData.name = PWSTR(name.as_mut_ptr());
        sublayer.weight = 0xFFFF;
        check(FwpmSubLayerAdd0(handle, &sublayer, None), "subcapa")?;

        // Identificador de aplicación del propio agente (para permitir su tráfico).
        let exe = std::env::current_exe()?;
        let wexe = wide(&exe.to_string_lossy());
        let mut app_id: *mut FWP_BYTE_BLOB = std::ptr::null_mut();
        check(FwpmGetAppIdFromFileName0(PCWSTR(wexe.as_ptr()), &mut app_id), "app id")?;

        for layer in [FWPM_LAYER_ALE_AUTH_CONNECT_V4, FWPM_LAYER_ALE_AUTH_CONNECT_V6] {
            // 1. Bloquear todo (peso mínimo)
            add_filter(handle, layer, "TestLock: bloquear", 0, FWP_ACTION_BLOCK, &mut [])?;

            // 2. Permitir loopback
            let mut loopback = [FWPM_FILTER_CONDITION0 {
                fieldKey: FWPM_CONDITION_FLAGS,
                matchType: FWP_MATCH_FLAGS_ALL_SET,
                conditionValue: FWP_CONDITION_VALUE0 {
                    r#type: FWP_UINT32,
                    Anonymous: FWP_CONDITION_VALUE0_0 { uint32: FWP_CONDITION_FLAG_IS_LOOPBACK },
                },
            }];
            add_filter(handle, layer, "TestLock: loopback", 15, FWP_ACTION_PERMIT, &mut loopback)?;

            // 3. Permitir el agente
            let mut agent = [FWPM_FILTER_CONDITION0 {
                fieldKey: FWPM_CONDITION_ALE_APP_ID,
                matchType: FWP_MATCH_EQUAL,
                conditionValue: FWP_CONDITION_VALUE0 {
                    r#type: FWP_BYTE_BLOB_TYPE,
                    Anonymous: FWP_CONDITION_VALUE0_0 { byteBlob: app_id },
                },
            }];
            add_filter(handle, layer, "TestLock: agente", 15, FWP_ACTION_PERMIT, &mut agent)?;

            // 4. DHCP (renovar IP)
            let mut dhcp = [FWPM_FILTER_CONDITION0 {
                fieldKey: FWPM_CONDITION_IP_REMOTE_PORT,
                matchType: FWP_MATCH_EQUAL,
                conditionValue: FWP_CONDITION_VALUE0 {
                    r#type: FWP_UINT16,
                    Anonymous: FWP_CONDITION_VALUE0_0 { uint16: if layer == FWPM_LAYER_ALE_AUTH_CONNECT_V4 { 67 } else { 547 } },
                },
            }];
            add_filter(handle, layer, "TestLock: DHCP", 15, FWP_ACTION_PERMIT, &mut dhcp)?;
        }

        let mut blob = app_id as *mut core::ffi::c_void;
        FwpmFreeMemory0(&mut blob);
        Ok(Engine { handle, allow_filters: Vec::new(), allowed: std::collections::HashSet::new() })
    }

    fn interfaces_dns() -> Vec<(String, String)> {
        // Interfaces TCP/IP y su DNS estático (vacío = DHCP), desde el registro.
        use winreg::enums::HKEY_LOCAL_MACHINE;
        let hklm = winreg::RegKey::predef(HKEY_LOCAL_MACHINE);
        let mut out = Vec::new();
        if let Ok(ifaces) = hklm.open_subkey(r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces") {
            for name in ifaces.enum_keys().flatten() {
                if let Ok(k) = ifaces.open_subkey(&name) {
                    let static_dns: String = k.get_value("NameServer").unwrap_or_default();
                    let dhcp_dns: String = k.get_value("DhcpNameServer").unwrap_or_default();
                    if !static_dns.is_empty() || !dhcp_dns.is_empty() {
                        out.push((name, static_dns));
                    }
                }
            }
        }
        out
    }

    fn set_interface_dns(guid: &str, servers: &str) {
        // PowerShell trabaja por alias/índice; usamos la clave de registro por GUID, que es universal,
        // y pedimos al servicio DNS que recargue la configuración.
        use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_SET_VALUE};
        let hklm = winreg::RegKey::predef(HKEY_LOCAL_MACHINE);
        let path = format!(r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces\{guid}");
        if let Ok(k) = hklm.open_subkey_with_flags(&path, KEY_SET_VALUE) {
            let _ = k.set_value("NameServer", &servers.to_string());
        }
    }
}

impl Firewall for WfpFirewall {
    fn engage(&self) -> anyhow::Result<()> {
        let _ = self.release();
        let saved = Self::interfaces_dns();
        super::save_state("windows_dns", &saved);
        for (guid, _) in &saved {
            Self::set_interface_dns(guid, "127.0.0.1");
        }
        *self.saved_dns.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = saved;
        let _ = run("ipconfig", &["/flushdns"], None);
        let _ = run("ipconfig", &["/registerdns"], None);
        let engine = unsafe { Self::open()? };
        *self.engine.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(engine);
        Ok(())
    }

    fn allow(&self, ips: &[IpAddr], _ttl: Duration) -> anyhow::Result<()> {
        let mut guard = self.engine.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(engine) = guard.as_mut() else { return Ok(()) };
        for ip in ips {
            if !engine.allowed.insert(*ip) {
                continue;
            }
            unsafe {
                let id = match ip {
                    IpAddr::V4(v4) => {
                        let mut cond = [FWPM_FILTER_CONDITION0 {
                            fieldKey: FWPM_CONDITION_IP_REMOTE_ADDRESS,
                            matchType: FWP_MATCH_EQUAL,
                            conditionValue: FWP_CONDITION_VALUE0 {
                                r#type: FWP_UINT32,
                                Anonymous: FWP_CONDITION_VALUE0_0 { uint32: u32::from(*v4) },
                            },
                        }];
                        add_filter(engine.handle, FWPM_LAYER_ALE_AUTH_CONNECT_V4, "TestLock: permitido", 10, FWP_ACTION_PERMIT, &mut cond)?
                    }
                    IpAddr::V6(v6) => {
                        let mut bytes = FWP_BYTE_ARRAY16 { byteArray16: v6.octets() };
                        let mut cond = [FWPM_FILTER_CONDITION0 {
                            fieldKey: FWPM_CONDITION_IP_REMOTE_ADDRESS,
                            matchType: FWP_MATCH_EQUAL,
                            conditionValue: FWP_CONDITION_VALUE0 {
                                r#type: FWP_BYTE_ARRAY16_TYPE,
                                Anonymous: FWP_CONDITION_VALUE0_0 { byteArray16: &mut bytes },
                            },
                        }];
                        add_filter(engine.handle, FWPM_LAYER_ALE_AUTH_CONNECT_V6, "TestLock: permitido", 10, FWP_ACTION_PERMIT, &mut cond)?
                    }
                };
                engine.allow_filters.push(id);
            }
        }
        Ok(())
    }

    fn release(&self) -> anyhow::Result<()> {
        if let Some(engine) = self.engine.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take() {
            // Cerrar la sesión dinámica elimina todos sus filtros y la subcapa.
            unsafe {
                FwpmEngineClose0(engine.handle);
            }
        }
        let mut saved = std::mem::take(&mut *self.saved_dns.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        if let Some(disk) = super::take_state::<Vec<(String, String)>>("windows_dns") {
            if saved.is_empty() {
                saved = disk;
            }
        }
        for (guid, original) in &saved {
            Self::set_interface_dns(guid, original);
        }
        if !saved.is_empty() {
            let _ = run("ipconfig", &["/flushdns"], None);
            let _ = run("ipconfig", &["/registerdns"], None);
        }
        Ok(())
    }

    fn upstream_dns(&self) -> Vec<IpAddr> {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        let hklm = winreg::RegKey::predef(HKEY_LOCAL_MACHINE);
        let mut out: Vec<IpAddr> = Vec::new();
        if let Ok(ifaces) = hklm.open_subkey(r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces") {
            for name in ifaces.enum_keys().flatten() {
                if let Ok(k) = ifaces.open_subkey(&name) {
                    for v in ["NameServer", "DhcpNameServer"] {
                        let s: String = k.get_value(v).unwrap_or_default();
                        out.extend(
                            s.split([',', ' '])
                                .filter_map(|x| x.trim().parse::<IpAddr>().ok())
                                .filter(|ip| !ip.is_loopback()),
                        );
                    }
                }
            }
        }
        out.dedup();
        if out.is_empty() {
            fallback_dns()
        } else {
            out
        }
    }

    fn dns_listen_port(&self) -> u16 {
        53
    }

    fn name(&self) -> &'static str {
        "WFP"
    }
}
