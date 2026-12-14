//! Linux: nftables (tabla propia `inet testlock`, se borra entera al terminar).

use std::net::IpAddr;
use std::time::Duration;

use super::{fallback_dns, run, Firewall};

pub struct NftFirewall;

impl NftFirewall {
    pub fn new() -> Self {
        Self
    }
}

pub(crate) fn ruleset(dns_port: u16) -> String {
    format!(
        r#"table inet testlock {{
  set allow4 {{ type ipv4_addr; flags timeout; }}
  set allow6 {{ type ipv6_addr; flags timeout; }}
  chain nat_out {{
    type nat hook output priority -100; policy accept;
    meta skuid 0 return
    ip daddr 127.0.0.0/8 return
    ip6 daddr ::1 return
    udp dport 53 redirect to :{dns_port}
    tcp dport 53 redirect to :{dns_port}
  }}
  chain out {{
    type filter hook output priority 0; policy drop;
    oifname "lo" accept
    meta skuid 0 accept
    ip daddr @allow4 accept
    ip6 daddr @allow6 accept
    ip6 nexthdr ipv6-icmp icmpv6 type {{ nd-neighbor-solicit, nd-router-solicit, nd-neighbor-advert }} accept
    udp dport {{ 67, 68 }} accept
    limit rate 10/second log prefix "testlock-drop " level info
  }}
}}
"#
    )
}

impl Firewall for NftFirewall {
    fn engage(&self) -> anyhow::Result<()> {
        let _ = self.release();
        run("nft", &["-f", "-"], Some(&ruleset(self.dns_listen_port())))?;
        Ok(())
    }

    fn allow(&self, ips: &[IpAddr], ttl: Duration) -> anyhow::Result<()> {
        let secs = ttl.as_secs().clamp(60, 3600);
        let v4: Vec<String> = ips.iter().filter(|i| i.is_ipv4()).map(|i| format!("{i} timeout {secs}s")).collect();
        let v6: Vec<String> = ips.iter().filter(|i| i.is_ipv6()).map(|i| format!("{i} timeout {secs}s")).collect();
        let mut script = String::new();
        // "add element" falla si ya existe con otro timeout: borrar antes no es atómico, así que usamos
        // un elemento por línea y toleramos errores de duplicado.
        for (set, list) in [("allow4", v4), ("allow6", v6)] {
            if !list.is_empty() {
                script.push_str(&format!("add element inet testlock {set} {{ {} }}\n", list.join(", ")));
            }
        }
        if !script.is_empty() {
            if let Err(e) = run("nft", &["-f", "-"], Some(&script)) {
                if !e.to_string().contains("File exists") {
                    return Err(e);
                }
            }
        }
        Ok(())
    }

    fn release(&self) -> anyhow::Result<()> {
        match run("nft", &["delete", "table", "inet", "testlock"], None) {
            Ok(_) => Ok(()),
            Err(e) if e.to_string().contains("No such file") => Ok(()),
            Err(e) => Err(e),
        }
    }

    fn upstream_dns(&self) -> Vec<IpAddr> {
        let mut out = Vec::new();
        // systemd-resolved guarda los servidores reales aquí; /etc/resolv.conf suele apuntar al stub 127.0.0.53.
        for f in ["/run/systemd/resolve/resolv.conf", "/etc/resolv.conf"] {
            if let Ok(text) = std::fs::read_to_string(f) {
                out.extend(parse_resolv_conf(&text));
            }
            if !out.is_empty() {
                break;
            }
        }
        if out.is_empty() {
            fallback_dns()
        } else {
            out
        }
    }

    fn dns_listen_port(&self) -> u16 {
        crate::paths::DNS_PORT
    }

    fn name(&self) -> &'static str {
        "nftables"
    }
}

pub(crate) fn parse_resolv_conf(text: &str) -> Vec<IpAddr> {
    text.lines()
        .filter_map(|l| l.trim().strip_prefix("nameserver"))
        .filter_map(|v| v.trim().split('%').next()?.parse::<IpAddr>().ok())
        .filter(|ip| !ip.is_loopback())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolv() {
        let t = "# x\nnameserver 127.0.0.53\nnameserver 158.42.1.1\nnameserver fe80::1%eth0\nsearch upv.es\n";
        let v = parse_resolv_conf(t);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].to_string(), "158.42.1.1");
    }

    #[test]
    fn ruleset_mentions_port() {
        let r = ruleset(47853);
        assert!(r.contains("redirect to :47853"));
        assert!(r.contains("policy drop"));
    }

    /// Solo con root y nft instalado: TESTLOCK_NFT_TEST=1 cargo test -p testlock-agent nft_live
    #[test]
    fn nft_live() {
        if std::env::var("TESTLOCK_NFT_TEST").is_err() {
            return;
        }
        let fw = NftFirewall::new();
        fw.engage().unwrap();
        fw.allow(&["192.0.2.10".parse().unwrap()], Duration::from_secs(120)).unwrap();
        fw.allow(&["192.0.2.10".parse().unwrap()], Duration::from_secs(120)).unwrap();
        let listed = run("nft", &["list", "set", "inet", "testlock", "allow4"], None).unwrap();
        assert!(listed.contains("192.0.2.10"));
        fw.release().unwrap();
        fw.release().unwrap();
    }
}
