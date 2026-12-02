//! Linux kernel `TProxy` transparent proxy firewall & policy routing management.
//!
//! Uses `nftables` (`table inet boxpilot_tproxy`) when available and automatically falls
//! back to `iptables` (`-t mangle`) + `ip rule` / `ip route`.
//!
//! Safety guarantees for remote SSH & cloud servers:
//! 1. `meta mark 0x1ed4 return` — bypasses all outbound sockets of `sing-box` (`route.default_mark`).
//! 2. `ct direction reply return` — never hijacks reply packets of incoming SSH (on any port) or hosted services.
//! 3. `fib daddr type { local, broadcast, anycast, multicast }` — never hijacks traffic addressed to the host itself.
//! 4. Private & reserved CIDR bypass (`100.64.0.0/10` covers CGNAT & cloud internal DNS/metadata endpoints,
//!    alongside RFC1918, loopback, link-local, and multicast ranges).

use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Result, bail};
use boxpilot_core::config::TPROXY_BYPASS_MARK;

use crate::server::run_root_script;

pub const TPROXY_FWMARK: u32 = 0x1ed5;
pub const TPROXY_TABLE: u32 = 100;

/// Transparent proxy mode exposed in Wizard & `[6]` Proxy Intake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransparentMode {
    Off,
    Tproxy,
    Tun,
}

impl TransparentMode {
    pub fn from_settings(s: &boxpilot_core::model::Settings) -> Self {
        if s.tun_enabled {
            Self::Tun
        } else if s.tproxy_enabled && is_tproxy_supported() {
            Self::Tproxy
        } else {
            Self::Off
        }
    }

    pub fn default_for_platform() -> Self {
        if is_tproxy_supported() {
            Self::Tproxy
        } else {
            Self::Off
        }
    }
}

pub fn is_tproxy_supported() -> bool {
    cfg!(target_os = "linux")
}

/// Checks whether Linux `TProxy` rules are currently active in `nftables` or `ip rule`.
pub fn is_tproxy_active() -> bool {
    if !cfg!(target_os = "linux") {
        return false;
    }
    if Path::new("/usr/sbin/ip").is_file() || Path::new("/sbin/ip").is_file() || Path::new("/bin/ip").is_file() {
        let ip_bin = ["/usr/sbin/ip", "/sbin/ip", "/bin/ip"]
            .into_iter()
            .find(|p| Path::new(p).is_file())
            .unwrap_or("ip");
        if let Ok(out) = Command::new(ip_bin)
            .args(["rule", "list"])
            .stdin(Stdio::null())
            .output()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            return text.contains(&format!("0x{TPROXY_FWMARK:x}")) || text.contains(&TPROXY_FWMARK.to_string());
        }
    }
    false
}

/// Builds the idempotent shell script that tears down any previous `boxpilot` TProxy / NAT bypass rules.
pub fn build_cleanup_script() -> String {
    format!(
        r#"
export PATH="/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:$PATH"
nft delete table inet boxpilot_tproxy 2>/dev/null || true

for ipt in iptables ip6tables; do
    if command -v "$ipt" >/dev/null 2>&1; then
        while "$ipt" -t nat -D OUTPUT -m mark --mark 0x{bypass:x} -j RETURN 2>/dev/null; do :; done
        while "$ipt" -t nat -D OUTPUT -m mark --mark 0x{fwmark:x} -j RETURN 2>/dev/null; do :; done
        "$ipt" -t mangle -D PREROUTING -j BOXPILOT_PRE 2>/dev/null || true
        "$ipt" -t mangle -D OUTPUT -j BOXPILOT_OUT 2>/dev/null || true
        "$ipt" -t mangle -F BOXPILOT_PRE 2>/dev/null || true
        "$ipt" -t mangle -X BOXPILOT_PRE 2>/dev/null || true
        "$ipt" -t mangle -F BOXPILOT_OUT 2>/dev/null || true
        "$ipt" -t mangle -X BOXPILOT_OUT 2>/dev/null || true
    fi
done

if command -v ip >/dev/null 2>&1; then
    while ip rule del fwmark 0x{fwmark:x} table {table} 2>/dev/null; do :; done
    ip route flush table {table} 2>/dev/null || true
    while ip -6 rule del fwmark 0x{fwmark:x} table {table} 2>/dev/null; do :; done
    ip -6 route flush table {table} 2>/dev/null || true
    ip link del BoxPilot 2>/dev/null || true
fi
"#,
        bypass = TPROXY_BYPASS_MARK,
        fwmark = TPROXY_FWMARK,
        table = TPROXY_TABLE,
    )
}

/// Builds the idempotent shell script that configures policy routing and `nftables` (with `iptables` fallback).
pub fn build_apply_script(port: u16, ipv6: bool) -> String {
    let cleanup = build_cleanup_script();
    let v6_route = if ipv6 {
        format!(
            "ip -6 rule add fwmark 0x{fwmark:x} table {table} || true\n\
             ip -6 route replace local ::/0 dev lo table {table} || true\n",
            fwmark = TPROXY_FWMARK,
            table = TPROXY_TABLE,
        )
    } else {
        String::new()
    };

    let nft_v6_pre = if ipv6 {
        format!(
            "meta nfproto ipv6 meta l4proto {{ tcp, udp }} tproxy ip6 to [::1]:{port} meta mark set 0x{fwmark:x} accept",
            port = port,
            fwmark = TPROXY_FWMARK,
        )
    } else {
        "meta nfproto ipv6 return".to_string()
    };

    let nft_v6_out = if ipv6 {
        format!(
            "meta nfproto ipv6 meta l4proto {{ tcp, udp }} meta mark set 0x{fwmark:x} accept",
            fwmark = TPROXY_FWMARK,
        )
    } else {
        "meta nfproto ipv6 return".to_string()
    };

    let ip6tables_block = if ipv6 {
        format!(
            r#"
    if command -v ip6tables >/dev/null 2>&1; then
        ip6tables -t mangle -N BOXPILOT_PRE
        ip6tables -t mangle -A BOXPILOT_PRE -m mark --mark 0x{bypass:x} -j RETURN
        ip6tables -t mangle -A BOXPILOT_PRE -m conntrack --ctdir REPLY -j RETURN
        ip6tables -t mangle -A BOXPILOT_PRE -m mark ! --mark 0x{fwmark:x} -m addrtype --dst-type LOCAL,BROADCAST,ANYCAST,MULTICAST -j RETURN
        for cidr6 in ::1/128 fc00::/7 fe80::/10 ff00::/8; do
            ip6tables -t mangle -A BOXPILOT_PRE -d "$cidr6" -j RETURN
        done
        ip6tables -t mangle -A BOXPILOT_PRE -p tcp -j TPROXY --on-ip ::1 --on-port {port} --tproxy-mark 0x{fwmark:x}
        ip6tables -t mangle -A BOXPILOT_PRE -p udp -j TPROXY --on-ip ::1 --on-port {port} --tproxy-mark 0x{fwmark:x}
        ip6tables -t mangle -A PREROUTING -j BOXPILOT_PRE

        ip6tables -t mangle -N BOXPILOT_OUT
        ip6tables -t mangle -A BOXPILOT_OUT -m mark --mark 0x{bypass:x} -j RETURN
        ip6tables -t mangle -A BOXPILOT_OUT -m conntrack --ctdir REPLY -j RETURN
        ip6tables -t mangle -A BOXPILOT_OUT -m addrtype --dst-type LOCAL,BROADCAST,ANYCAST,MULTICAST -j RETURN
        for cidr6 in ::1/128 fc00::/7 fe80::/10 ff00::/8; do
            ip6tables -t mangle -A BOXPILOT_OUT -d "$cidr6" -j RETURN
        done
        ip6tables -t mangle -A BOXPILOT_OUT -p tcp -j MARK --set-mark 0x{fwmark:x}
        ip6tables -t mangle -A BOXPILOT_OUT -p udp -j MARK --set-mark 0x{fwmark:x}
        ip6tables -t mangle -A OUTPUT -j BOXPILOT_OUT
    fi
"#,
            bypass = TPROXY_BYPASS_MARK,
            fwmark = TPROXY_FWMARK,
            port = port,
        )
    } else {
        String::new()
    };

    format!(
        r#"{cleanup}
modprobe nft_tproxy 2>/dev/null || true
modprobe xt_TPROXY 2>/dev/null || true

# Exempt sing-box's own marked outbound sockets (`0x1ed4`) AND TProxy-captured local sockets (`0x1ed5`)
# from any host `nat OUTPUT` port-443/80 DNAT redirectors.
for ipt in iptables ip6tables; do
    if command -v "$ipt" >/dev/null 2>&1; then
        "$ipt" -t nat -I OUTPUT 1 -m mark --mark 0x{fwmark:x} -j RETURN 2>/dev/null || true
        "$ipt" -t nat -I OUTPUT 1 -m mark --mark 0x{bypass:x} -j RETURN 2>/dev/null || true
    fi
done

ip rule add fwmark 0x{fwmark:x} table {table}
ip route replace local 0.0.0.0/0 dev lo table {table}
{v6_route}

apply_nft() {{
    command -v nft >/dev/null 2>&1 || return 1
    nft -f - <<'NFT_EOF'
table inet boxpilot_tproxy {{
    set bypass_v4 {{
        type ipv4_addr
        flags interval
        elements = {{
            0.0.0.0/8,
            10.0.0.0/8,
            100.64.0.0/10,
            127.0.0.0/8,
            169.254.0.0/16,
            172.16.0.0/12,
            192.168.0.0/16,
            224.0.0.0/4,
            240.0.0.0/4
        }}
    }}

    set bypass_v6 {{
        type ipv6_addr
        flags interval
        elements = {{
            ::1/128,
            fc00::/7,
            fe80::/10,
            ff00::/8
        }}
    }}

    chain prerouting {{
        type filter hook prerouting priority mangle; policy accept;
        meta mark 0x{bypass:x} return
        ct direction reply return
        meta l4proto != {{ tcp, udp }} return
        ip daddr 127.0.0.0/8 return
        ip6 daddr ::1/128 return
        meta nfproto ipv4 meta l4proto {{ tcp, udp }} th dport 53 tproxy ip to 127.0.0.1:{port} meta mark set 0x{fwmark:x} accept
        fib daddr type {{ local, broadcast, anycast, multicast }} meta mark != 0x{fwmark:x} return
        ip daddr @bypass_v4 return
        ip6 daddr @bypass_v6 return
        meta nfproto ipv4 meta l4proto {{ tcp, udp }} tproxy ip to 127.0.0.1:{port} meta mark set 0x{fwmark:x} accept
        {nft_v6_pre}
    }}

    chain output {{
        type route hook output priority mangle; policy accept;
        meta mark 0x{bypass:x} return
        ct direction reply return
        meta l4proto != {{ tcp, udp }} return
        ip daddr 127.0.0.0/8 return
        ip6 daddr ::1/128 return
        meta nfproto ipv4 meta l4proto {{ tcp, udp }} th dport 53 meta mark set 0x{fwmark:x} accept
        fib daddr type {{ local, broadcast, anycast, multicast }} return
        ip daddr @bypass_v4 return
        ip6 daddr @bypass_v6 return
        meta nfproto ipv4 meta l4proto {{ tcp, udp }} meta mark set 0x{fwmark:x} accept
        {nft_v6_out}
    }}
}}
NFT_EOF
}}

apply_iptables() {{
    command -v iptables >/dev/null 2>&1 || return 1
    iptables -t mangle -N BOXPILOT_PRE
    iptables -t mangle -A BOXPILOT_PRE -m mark --mark 0x{bypass:x} -j RETURN
    iptables -t mangle -A BOXPILOT_PRE -m conntrack --ctdir REPLY -j RETURN
    iptables -t mangle -A BOXPILOT_PRE -d 127.0.0.0/8 -j RETURN
    iptables -t mangle -A BOXPILOT_PRE -p udp --dport 53 -j TPROXY --on-ip 127.0.0.1 --on-port {port} --tproxy-mark 0x{fwmark:x}
    iptables -t mangle -A BOXPILOT_PRE -p tcp --dport 53 -j TPROXY --on-ip 127.0.0.1 --on-port {port} --tproxy-mark 0x{fwmark:x}
    iptables -t mangle -A BOXPILOT_PRE -m mark ! --mark 0x{fwmark:x} -m addrtype --dst-type LOCAL,BROADCAST,ANYCAST,MULTICAST -j RETURN
    for cidr in 0.0.0.0/8 10.0.0.0/8 100.64.0.0/10 127.0.0.0/8 169.254.0.0/16 172.16.0.0/12 192.168.0.0/16 224.0.0.0/4 240.0.0.0/4; do
        iptables -t mangle -A BOXPILOT_PRE -d "$cidr" -j RETURN
    done
    iptables -t mangle -A BOXPILOT_PRE -p tcp -j TPROXY --on-ip 127.0.0.1 --on-port {port} --tproxy-mark 0x{fwmark:x}
    iptables -t mangle -A BOXPILOT_PRE -p udp -j TPROXY --on-ip 127.0.0.1 --on-port {port} --tproxy-mark 0x{fwmark:x}
    iptables -t mangle -A PREROUTING -j BOXPILOT_PRE

    iptables -t mangle -N BOXPILOT_OUT
    iptables -t mangle -A BOXPILOT_OUT -m mark --mark 0x{bypass:x} -j RETURN
    iptables -t mangle -A BOXPILOT_OUT -m conntrack --ctdir REPLY -j RETURN
    iptables -t mangle -A BOXPILOT_OUT -d 127.0.0.0/8 -j RETURN
    iptables -t mangle -A BOXPILOT_OUT -p udp --dport 53 -j MARK --set-mark 0x{fwmark:x}
    iptables -t mangle -A BOXPILOT_OUT -p udp --dport 53 -j ACCEPT
    iptables -t mangle -A BOXPILOT_OUT -p tcp --dport 53 -j MARK --set-mark 0x{fwmark:x}
    iptables -t mangle -A BOXPILOT_OUT -p tcp --dport 53 -j ACCEPT
    iptables -t mangle -A BOXPILOT_OUT -m addrtype --dst-type LOCAL,BROADCAST,ANYCAST,MULTICAST -j RETURN
    for cidr in 0.0.0.0/8 10.0.0.0/8 100.64.0.0/10 127.0.0.0/8 169.254.0.0/16 172.16.0.0/12 192.168.0.0/16 224.0.0.0/4 240.0.0.0/4; do
        iptables -t mangle -A BOXPILOT_OUT -d "$cidr" -j RETURN
    done
    iptables -t mangle -A BOXPILOT_OUT -p tcp -j MARK --set-mark 0x{fwmark:x}
    iptables -t mangle -A BOXPILOT_OUT -p udp -j MARK --set-mark 0x{fwmark:x}
    iptables -t mangle -A OUTPUT -j BOXPILOT_OUT
{ip6tables_block}
}}

if ! apply_nft 2>/dev/null; then
    nft delete table inet boxpilot_tproxy 2>/dev/null || true
    apply_iptables
fi
"#,
        cleanup = cleanup,
        fwmark = TPROXY_FWMARK,
        table = TPROXY_TABLE,
        v6_route = v6_route,
        bypass = TPROXY_BYPASS_MARK,
        port = port,
        nft_v6_pre = nft_v6_pre,
        nft_v6_out = nft_v6_out,
        ip6tables_block = ip6tables_block,
    )
}

pub fn apply_tproxy_rules(port: u16, ipv6: bool, password: Option<&str>) -> Result<()> {
    if !cfg!(target_os = "linux") {
        bail!("Linux TProxy is only supported on Linux kernels");
    }
    let script = build_apply_script(port, ipv6);
    run_root_script(&script, password)
}

pub fn cleanup_tproxy_rules(password: Option<&str>) -> Result<()> {
    if !cfg!(target_os = "linux") {
        return Ok(());
    }
    let script = build_cleanup_script();
    run_root_script(&script, password)
}

/// Best-effort silent cleanup on service stop / reset (uses root or `sudo -n` without blocking).
pub fn cleanup_tproxy_quiet() {
    if cfg!(target_os = "linux") {
        let _ = cleanup_tproxy_rules(None);
    }
}

/// Exempts `sing-box` outbound sockets (`SO_MARK = 0x1ed4`) from host `nat OUTPUT` DNAT redirectors
/// even when running in port-only mode as root on Linux.
pub fn apply_nat_bypass_only_quiet() {
    if !cfg!(target_os = "linux") || !boxpilot_core::sys::is_elevated() {
        return;
    }
    let script = format!(
        r#"
export PATH="/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:$PATH"
for ipt in iptables ip6tables; do
    if command -v "$ipt" >/dev/null 2>&1; then
        while "$ipt" -t nat -D OUTPUT -m mark --mark 0x{bypass:x} -j RETURN 2>/dev/null; do :; done
        "$ipt" -t nat -I OUTPUT 1 -m mark --mark 0x{bypass:x} -j RETURN 2>/dev/null || true
    fi
done
"#,
        bypass = TPROXY_BYPASS_MARK,
    );
    let _ = run_root_script(&script, None);
}

/// Pre-flight check for non-root users: ensures `sing-box` has `CAP_NET_ADMIN` (via `setcap` / `04755`)
/// AND refreshes `sudo` timestamp if password is supplied so `DetachedCoreHost::start` can install
/// `nft` / `ip rule` transparently.
pub fn prepare_tproxy_privileges(core_path: &Path, password: Option<&str>) -> Result<()> {
    if !cfg!(target_os = "linux") {
        bail!("Linux TProxy is only supported on Linux kernels");
    }
    let need_cap = core_path.is_file() && !boxpilot_core::sys::is_elevated() && !boxpilot_core::sys::core_tun_privileged(core_path);
    if boxpilot_core::sys::is_elevated() {
        return Ok(());
    }
    let core_quoted = format!("'{}'", core_path.to_string_lossy().replace('\'', "'\\''"));
    let cap_snippet = if need_cap {
        format!(
            "if command -v setcap >/dev/null 2>&1 && setcap cap_net_admin,cap_net_raw,cap_net_bind_service=ep {core_quoted} 2>/dev/null; then :; \
             else chown 0:0 {core_quoted} && chmod 04755 {core_quoted}; fi\n"
        )
    } else {
        "true\n".to_string()
    };
    run_root_script(&cap_snippet, password)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_scripts_include_ssh_and_cloud_metadata_bypasses() {
        let s = build_apply_script(7893, false);
        assert!(s.contains("100.64.0.0/10"));
        assert!(s.contains("ct direction reply return"));
        assert!(s.contains("meta mark 0x1ed4 return"));
        assert!(s.contains("tproxy ip to 127.0.0.1:7893"));
        assert!(s.contains("meta nfproto ipv6 return"));

        let s6 = build_apply_script(7893, true);
        assert!(s6.contains("tproxy ip6 to [::1]:7893"));
    }
}
