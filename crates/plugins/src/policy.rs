//! Deny-by-default outbound HTTP policy.
//!
//! Every plugin request must match an explicit manifest rule and resolve only
//! to globally routable addresses. The host still performs the request; guests
//! never receive raw sockets.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};

use url::Url;

use lazypock_core::{Error, Result};

use crate::manifest::NetworkRule;

#[derive(Debug, Clone)]
pub struct HttpPolicy {
    rules: Vec<NetworkRule>,
}

impl HttpPolicy {
    pub fn new(rules: Vec<NetworkRule>) -> Self {
        Self { rules }
    }

    pub fn from_manifest(manifest: &crate::manifest::PluginManifest) -> Result<Self> {
        Ok(Self::new(manifest.network_rules()?))
    }

    pub fn rules(&self) -> &[NetworkRule] {
        &self.rules
    }

    /// Parse and authorize a URL and method. Rejects credentials in the URL,
    /// plain HTTP, non-allowlisted hosts/ports/methods and traversal paths.
    pub fn authorize(&self, method: &str, raw_url: &str) -> Result<Url> {
        if raw_url.len() > 2048 || raw_url.contains('\0') {
            return Err(denied("invalid plugin URL"));
        }
        let url = Url::parse(raw_url).map_err(|_| denied("invalid plugin URL"))?;
        if url.scheme() != "https" {
            return Err(denied("plugin HTTP must use https"));
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(denied("credentials in plugin URLs are not allowed"));
        }
        if url.fragment().is_some() {
            return Err(denied("fragments in plugin URLs are not allowed"));
        }
        let host = url
            .host_str()
            .ok_or_else(|| denied("plugin URL has no host"))?
            .trim_end_matches('.')
            .to_ascii_lowercase();
        let port = url
            .port_or_known_default()
            .ok_or_else(|| denied("plugin URL has no port"))?;
        let method = method.to_ascii_uppercase();
        let path = url.path();

        let allowed = self.rules.iter().any(|rule| {
            rule.host.eq_ignore_ascii_case(&host)
                && rule.port == port
                && rule.methods.iter().any(|m| m.eq_ignore_ascii_case(&method))
                && prefix_matches(&rule.path_prefix, path)
        });
        if !allowed {
            return Err(denied(format!(
                "network permission denied for {method} {host}:{port}{path}"
            )));
        }
        Ok(url)
    }

    /// Resolve the host and require every returned address to be public.
    /// Callers must pin the connection to one of these addresses when sending
    /// to avoid DNS rebinding between validation and connection.
    pub fn resolve_public_sync(&self, url: &Url) -> Result<Vec<SocketAddr>> {
        let host = url
            .host_str()
            .ok_or_else(|| denied("plugin URL has no host"))?;
        let port = url
            .port_or_known_default()
            .ok_or_else(|| denied("plugin URL has no port"))?;
        let addrs: Vec<SocketAddr> = (host, port)
            .to_socket_addrs()
            .map_err(|_| denied("plugin host did not resolve"))?
            .collect();
        if addrs.is_empty() {
            return Err(denied("plugin host did not resolve"));
        }
        if addrs.iter().any(|addr| !ip_allowed(addr.ip())) {
            return Err(denied(
                "plugin host resolves to a private or reserved address",
            ));
        }
        Ok(addrs)
    }

    pub async fn resolve_public(&self, url: &Url) -> Result<Vec<SocketAddr>> {
        let host = url
            .host_str()
            .ok_or_else(|| denied("plugin URL has no host"))?;
        let port = url
            .port_or_known_default()
            .ok_or_else(|| denied("plugin URL has no port"))?;
        let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host, port))
            .await
            .map_err(|_| denied("plugin host did not resolve"))?
            .collect();
        if addrs.is_empty() {
            return Err(denied("plugin host did not resolve"));
        }
        if addrs.iter().any(|addr| !ip_allowed(addr.ip())) {
            return Err(denied(
                "plugin host resolves to a private or reserved address",
            ));
        }
        Ok(addrs)
    }
}

fn prefix_matches(prefix: &str, path: &str) -> bool {
    if !path.starts_with(prefix) {
        return false;
    }
    if prefix.ends_with('/') || prefix == "/" {
        return true;
    }
    path.len() == prefix.len() || path.as_bytes().get(prefix.len()) == Some(&b'/')
}

fn denied(msg: impl Into<String>) -> Error {
    Error::Forbidden(msg.into())
}

/// Whether an address is globally routable enough to be an outbound plugin
/// target. This is intentionally conservative: block loopback, private,
/// link-local, carrier-grade NAT, documentation, benchmarking, multicast and
/// unspecified ranges.
pub fn ip_allowed(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ipv4_allowed(ip),
        IpAddr::V6(ip) => ipv6_allowed(ip),
    }
}

fn ipv4_allowed(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || octets[0] == 0
        || (octets[0] == 100 && (octets[1] & 0xc0) == 64) // 100.64.0.0/10
        || (octets[0] == 192 && octets[1] == 0 && octets[2] == 0) // 192.0.0.0/24
        || (octets[0] == 192 && octets[1] == 0 && octets[2] == 2) // 192.0.2.0/24
        || (octets[0] == 198 && (octets[1] & 0xfe) == 18) // 198.18.0.0/15
        || (octets[0] == 198 && octets[1] == 51 && octets[2] == 100) // 198.51.100.0/24
        || (octets[0] == 203 && octets[1] == 0 && octets[2] == 113) // 203.0.113.0/24
        || octets[0] >= 240)
}

fn ipv6_allowed(ip: Ipv6Addr) -> bool {
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return ipv4_allowed(mapped);
    }
    let segments = ip.segments();
    !(
        ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_multicast()
        || ip.is_unique_local()
        || ip.is_unicast_link_local()
        || (segments[0] == 0x2001 && segments[1] == 0x0db8) // documentation
        || (segments[0] == 0x0100 && segments[1] == 0 && segments[2] == 0 && segments[3] == 0) // discard-only
        || (segments[0] & 0xfff0) == 0x0100
        // 100::/12-ish reserved shared
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{NetworkRule, PluginManifest};

    fn policy() -> HttpPolicy {
        HttpPolicy::new(vec![NetworkRule {
            host: "api.example.com".into(),
            port: 443,
            methods: vec!["GET".into(), "POST".into()],
            path_prefix: "/v1/".into(),
        }])
    }

    #[test]
    fn allows_exact_https_rule_and_path() {
        let url = policy()
            .authorize("POST", "https://api.example.com/v1/pay")
            .unwrap();
        assert_eq!(url.host_str(), Some("api.example.com"));
    }

    #[test]
    fn denies_other_host_port_method_path_and_scheme() {
        let p = policy();
        for (method, url) in [
            ("GET", "https://evil.example.com/v1/pay"),
            ("GET", "https://api.example.com:8443/v1/pay"),
            ("DELETE", "https://api.example.com/v1/pay"),
            ("GET", "https://api.example.com/v10/pay"),
            ("GET", "https://api.example.com/v1/../secret"),
            ("GET", "http://api.example.com/v1/pay"),
            ("GET", "https://user:pass@api.example.com/v1/pay"),
            ("GET", "https://api.example.com/v1/pay#fragment"),
        ] {
            assert!(p.authorize(method, url).is_err(), "{method} {url}");
        }
    }

    #[test]
    fn denies_private_and_reserved_addresses() {
        for raw in [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "::",
            "fe80::1",
            "fc00::1",
            "ff02::1",
            "::ffff:127.0.0.1",
        ] {
            let ip: IpAddr = raw.parse().unwrap();
            assert!(!ip_allowed(ip), "{raw}");
        }
        assert!(ip_allowed("8.8.8.8".parse().unwrap()));
        assert!(ip_allowed("2606:4700:4700::1111".parse().unwrap()));
    }

    #[tokio::test]
    async fn rejects_loopback_resolution() {
        let p = HttpPolicy::new(vec![NetworkRule {
            host: "localhost".into(),
            port: 443,
            methods: vec!["GET".into()],
            path_prefix: "/".into(),
        }]);
        let url = p.authorize("GET", "https://localhost/").unwrap();
        assert!(p.resolve_public(&url).await.is_err());
    }

    #[test]
    fn bare_network_host_rule_is_parsed_from_manifest() {
        let m = PluginManifest::parse(
            "id = \"p\"\nname = \"P\"\nversion = \"1.0.0\"\napi = 1\nentry = \"p.wasm\"\n[permissions]\nnetwork = [\"api.example.com\"]",
        )
        .unwrap();
        let p = HttpPolicy::from_manifest(&m).unwrap();
        assert!(p.authorize("GET", "https://api.example.com/").is_ok());
        assert!(p.authorize("POST", "https://api.example.com/").is_err());
    }
}
