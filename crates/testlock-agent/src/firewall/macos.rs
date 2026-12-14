//! macOS: pf en el ancla `com.apple/testlock` (evaluada por la configuración por defecto de /etc/pf.conf)
//! + DNS de cada servicio de red apuntando al proxy del agente.
//!
//! Más adelante se puede sustituir por un Network Extension (NEFilterDataProvider) cuando Apple
//! conceda el entitlement; esta versión no necesita entitlements especiales, solo root.

use std::net::IpAddr;
use std::sync::Mutex;
use std::time::Duration;

use super::{fallback_dns, run, Firewall};

const ANCHOR: &str = "com.apple/testlock";
const TABLE: &str = "testlock_allow";

pub struct PfFirewall {
    /// Token de `pfctl -E` para liberar la referencia al terminar.
    token: Mutex<Option<String>>,
    /// DNS originales por servicio de red, para restaurarlos.
    saved_dns: Mutex<Vec<(String, Vec<String>)>>,
}

impl PfFirewall {
    pub fn new() -> Self {
        Self { token: Mutex::new(None), saved_dns: Mutex::new(Vec::new()) }
    }

    fn services() -> Vec<String> {
        run("networksetup", &["-listallnetworkservices"], None)
            .map(|out| {
                out.lines()
                    .skip(1) // "An asterisk (*) denotes that a network service is disabled."
                    .filter(|l| !l.starts_with('*') && !l.trim().is_empty())
                    .map(|l| l.trim().to_string())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn dns_of(service: &str) -> Vec<String> {
        run("networksetup", &["-getdnsservers", service], None)
            .map(|o| o.lines().filter(|l| l.parse::<IpAddr>().is_ok()).map(str::to_string).collect())
            .unwrap_or_default()
    }
}

fn rules() -> String {
    format!(
        "table <{TABLE}> persist\n\
         pass out quick on lo0 all\n\
         pass out quick proto {{ tcp udp }} all user root\n\
         pass out quick to <{TABLE}>\n\
         pass out quick inet proto udp from any port 68 to any port 67\n\
         block drop out quick all\n"
    )
}

impl Firewall for PfFirewall {
    fn engage(&self) -> anyhow::Result<()> {
        let _ = self.release();
        // Guardar y redirigir DNS
        let mut saved = Vec::new();
        for s in Self::services() {
            saved.push((s.clone(), Self::dns_of(&s)));
            run("networksetup", &["-setdnsservers", &s, "127.0.0.1"], None)?;
        }
        super::save_state("macos_dns", &saved);
        *self.saved_dns.lock().unwrap() = saved;
        run("pfctl", &["-a", ANCHOR, "-f", "-"], Some(&rules()))?;
        let out = run("pfctl", &["-E"], None).unwrap_or_default();
        let token = out.lines().find_map(|l| l.strip_prefix("Token : ")).map(|t| t.trim().to_string());
        *self.token.lock().unwrap() = token;
        let _ = run("dscacheutil", &["-flushcache"], None);
        let _ = run("killall", &["-HUP", "mDNSResponder"], None);
        Ok(())
    }

    fn allow(&self, ips: &[IpAddr], _ttl: Duration) -> anyhow::Result<()> {
        if ips.is_empty() {
            return Ok(());
        }
        let mut args = vec!["-a", ANCHOR, "-t", TABLE, "-T", "add"];
        let list: Vec<String> = ips.iter().map(|i| i.to_string()).collect();
        args.extend(list.iter().map(String::as_str));
        run("pfctl", &args, None)?;
        Ok(())
    }

    fn release(&self) -> anyhow::Result<()> {
        let _ = run("pfctl", &["-a", ANCHOR, "-F", "all"], None);
        if let Some(t) = self.token.lock().unwrap().take() {
            let _ = run("pfctl", &["-X", &t], None);
        }
        let mut saved = std::mem::take(&mut *self.saved_dns.lock().unwrap());
        if let Some(from_disk) = super::take_state::<Vec<(String, Vec<String>)>>("macos_dns") {
            if saved.is_empty() {
                saved = from_disk;
            }
        }
        for (service, servers) in saved {
            let mut args = vec!["-setdnsservers".to_string(), service];
            if servers.is_empty() {
                args.push("Empty".into());
            } else {
                args.extend(servers);
            }
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let _ = run("networksetup", &refs, None);
        }
        let _ = run("dscacheutil", &["-flushcache"], None);
        Ok(())
    }

    fn upstream_dns(&self) -> Vec<IpAddr> {
        let out = run("scutil", &["--dns"], None).unwrap_or_default();
        let mut v: Vec<IpAddr> = out
            .lines()
            .filter_map(|l| l.trim().strip_prefix("nameserver[").and_then(|r| r.split(": ").nth(1)))
            .filter_map(|s| s.trim().parse::<IpAddr>().ok())
            .filter(|ip| !ip.is_loopback())
            .collect();
        v.dedup();
        if v.is_empty() {
            fallback_dns()
        } else {
            v
        }
    }

    fn dns_listen_port(&self) -> u16 {
        53
    }

    fn name(&self) -> &'static str {
        "pf"
    }
}
