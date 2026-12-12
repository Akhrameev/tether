//! Which peers count as "on the local network", and which as "on a Tailscale tailnet". The host
//! only talks to these, and only to the second kind when the person allows it: they are separate
//! permissions, so neither function covers the other's addresses beyond what is noted below.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// True for loopback, private (RFC 1918), link-local, and IPv6 unique-local addresses.
/// Accepts `fe80::1%en0`, `[::1]` and IPv4-mapped IPv6 addresses.
pub fn is_local_network_address(address: &str) -> bool {
    let trimmed = address.trim().trim_start_matches('[').trim_end_matches(']');
    let without_scope = trimmed.split('%').next().unwrap_or(trimmed);
    match without_scope.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => is_local_v4(v4),
        Ok(IpAddr::V6(v6)) => is_local_v6(v6),
        Err(_) => false,
    }
}

fn is_local_v4(address: Ipv4Addr) -> bool {
    address.is_loopback() || address.is_private() || address.is_link_local()
}

fn is_local_v6(address: Ipv6Addr) -> bool {
    if let Some(v4) = address.to_ipv4_mapped() {
        return is_local_v4(v4);
    }
    let first = address.segments()[0];
    address.is_loopback()
        || (first & 0xffc0) == 0xfe80 // link-local fe80::/10
        || (first & 0xfe00) == 0xfc00 // unique local fc00::/7
}

/// True for the addresses Tailscale gives the machines on a tailnet: IPv4 in the carrier-grade NAT
/// range `100.64.0.0/10` and IPv6 in `fd7a:115c:a1e0::/48`. Takes the same forms as
/// [`is_local_network_address`]: brackets, a scope (`%utun4`) and IPv4-mapped IPv6 addresses.
///
/// The IPv6 range is unique-local, so [`is_local_network_address`] is true for it as well; a
/// caller that keeps the two permissions apart checks this function first.
pub fn is_tailscale_address(address: &str) -> bool {
    let trimmed = address.trim().trim_start_matches('[').trim_end_matches(']');
    let without_scope = trimmed.split('%').next().unwrap_or(trimmed);
    match without_scope.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => is_tailscale_v4(v4),
        Ok(IpAddr::V6(v6)) => match v6.to_ipv4_mapped() {
            Some(v4) => is_tailscale_v4(v4),
            None => {
                let segments = v6.segments();
                segments[0] == 0xfd7a && segments[1] == 0x115c && segments[2] == 0xa1e0
            }
        },
        Err(_) => false,
    }
}

fn is_tailscale_v4(address: Ipv4Addr) -> bool {
    let [first, second, ..] = address.octets();
    first == 100 && (second & 0xc0) == 64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tailscale_addresses() {
        for address in [
            "100.64.0.5",
            "100.100.100.100",
            "100.127.255.254",
            "[100.64.0.5]",
            "fd7a:115c:a1e0::5",
            "[fd7a:115c:a1e0:ab12::5]",
            "fd7a:115c:a1e0::5%utun4",
            "::ffff:100.64.0.5",
            " 100.80.1.2 ",
        ] {
            assert!(is_tailscale_address(address), "{address}");
        }
    }

    #[test]
    fn other_addresses_are_not_tailscale() {
        for address in [
            "100.63.255.255",
            "100.128.0.1",
            "10.1.2.3",
            "192.168.1.20",
            "127.0.0.1",
            "fd7a:115c:a1e1::5",
            "fd12:3456::1",
            "fe80::1%en0",
            "::1",
            "::ffff:192.168.1.2",
            "test-mac.example-tailnet.ts.net",
            "",
        ] {
            assert!(!is_tailscale_address(address), "{address}");
        }
    }

    #[test]
    fn the_permissions_stay_apart() {
        // Tailscale's IPv4 range is not the local network; its IPv6 range is unique-local and so
        // passes both checks, which is why callers ask about Tailscale first.
        assert!(!is_local_network_address("100.64.0.5"));
        assert!(is_local_network_address("fd7a:115c:a1e0::5"));
    }

    #[test]
    fn local_addresses() {
        for address in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.9",
            "192.168.1.20",
            "169.254.3.4",
            "::1",
            "[::1]",
            "fe80::1%en0",
            "fd12:3456::1",
            "::ffff:192.168.1.2",
        ] {
            assert!(is_local_network_address(address), "{address}");
        }
    }

    #[test]
    fn public_addresses() {
        for address in [
            "8.8.8.8",
            "172.32.0.1",
            "100.64.0.1",
            "2001:4860::8888",
            "::ffff:8.8.8.8",
            "example.com",
            "",
        ] {
            assert!(!is_local_network_address(address), "{address}");
        }
    }
}
