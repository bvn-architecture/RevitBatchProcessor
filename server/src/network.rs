//! Who may reach the server.

use std::net::IpAddr;

/// Whether an address is this machine or on a local network.
pub fn is_local(address: IpAddr) -> bool {
    match address.to_canonical() {
        IpAddr::V4(a) => a.is_loopback() || a.is_private() || a.is_link_local(),
        IpAddr::V6(a) => a.is_loopback() || a.is_unique_local() || a.is_unicast_link_local(),
    }
}

/// Whether a `Host` header names this server: an address, `localhost`, the machine's name or
/// one of `also`. A web site's own name pointed at this address is none of these.
pub fn is_own_name(host: &str, also: &[String]) -> bool {
    let name = if let Some(rest) = host.strip_prefix('[') {
        rest.split(']').next().unwrap_or_default()
    } else if host.matches(':').count() == 1 {
        host.split(':').next().unwrap_or_default()
    } else {
        host
    };
    if name.parse::<IpAddr>().is_ok() || name.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let machine = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok();
    let machine = machine
        .iter()
        .flat_map(|m| ["", ".local", ".lan", ".home"].map(|suffix| format!("{m}{suffix}")));
    also.iter()
        .cloned()
        .chain(machine)
        .any(|own| own.eq_ignore_ascii_case(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local_addresses() {
        for local in [
            "127.0.0.1",
            "192.168.0.5",
            "10.1.2.3",
            "172.16.0.1",
            "::1",
            "fe80::1",
            "fd00::2",
            "::ffff:192.168.0.5",
        ] {
            assert!(is_local(local.parse().unwrap()), "{local}");
        }
        for outside in [
            "8.8.8.8",
            "172.32.0.1",
            "100.64.0.1",
            "2001:db8::1",
            "::ffff:8.8.8.8",
        ] {
            assert!(!is_local(outside.parse().unwrap()), "{outside}");
        }
    }

    #[test]
    fn a_web_sites_name_is_not_ours() {
        let also = vec!["revit-pc".to_string()];
        for own in [
            "192.168.0.5:8741",
            "[::1]:8741",
            "localhost:8741",
            "Revit-PC:8741",
        ] {
            assert!(is_own_name(own, &also), "{own}");
        }
        assert!(!is_own_name("evil.example:8741", &also));
        assert!(!is_own_name("revit-pc.evil.example", &also));
    }
}
