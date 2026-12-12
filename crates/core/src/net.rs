//! Just enough CIDR to say whether an address is one of ours.
//!
//! A hop in `X-Forwarded-For` is only believed when the address that sent it is on
//! `LAZYPOCK_TRUSTED_PROXIES`; nothing else here needs a routing library.
//!
//! shortcut: same family only. An IPv4 proxy peering over IPv4-mapped IPv6 does not
//! match a plain IPv4 CIDR; add the mapped form to the list when that is the setup.

use std::fmt;
use std::net::IpAddr;
use std::str::FromStr;

use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Net {
    addr: IpAddr,
    bits: u8,
}

#[derive(Debug, Error, PartialEq, Eq)]
#[error("not an address or CIDR: {0:?}")]
pub struct ParseNet(String);

impl Net {
    /// An address belongs to itself, so a bare address is a `/32` or a `/128`.
    pub fn new(addr: IpAddr, bits: u8) -> Result<Self, ParseNet> {
        let full = if addr.is_ipv4() { 32 } else { 128 };
        if bits > full {
            return Err(ParseNet(format!("{addr}/{bits}")));
        }
        Ok(Net { addr, bits })
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        match (self.addr, ip) {
            (IpAddr::V4(net), IpAddr::V4(ip)) => {
                mask(u128::from(u32::from(net)), self.bits, 32)
                    == mask(u128::from(u32::from(ip)), self.bits, 32)
            }
            (IpAddr::V6(net), IpAddr::V6(ip)) => {
                mask(u128::from(net), self.bits, 128) == mask(u128::from(ip), self.bits, 128)
            }
            _ => false,
        }
    }
}

/// The address with every bit below `bits` cleared.
fn mask(addr: u128, bits: u8, full: u8) -> u128 {
    if bits == 0 {
        return 0;
    }
    addr & (!0u128 << (full - bits))
}

impl fmt::Display for Net {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.addr, self.bits)
    }
}

impl FromStr for Net {
    type Err = ParseNet;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let text = text.trim();
        let (addr, bits) = match text.split_once('/') {
            Some((addr, bits)) => {
                let bits: u8 = bits.trim().parse().map_err(|_| ParseNet(text.into()))?;
                (addr.trim(), Some(bits))
            }
            None => (text, None),
        };
        let addr: IpAddr = addr.parse().map_err(|_| ParseNet(text.into()))?;
        let bits = bits.unwrap_or(if addr.is_ipv4() { 32 } else { 128 });
        Net::new(addr, bits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cidr_holds_its_own_addresses_only() {
        let net: Net = "10.0.0.0/8".parse().unwrap();
        assert!(net.contains("10.1.2.3".parse().unwrap()));
        assert!(!net.contains("11.1.2.3".parse().unwrap()));
        let host: Net = "192.168.1.7".parse().unwrap();
        assert!(host.contains("192.168.1.7".parse().unwrap()));
        assert!(!host.contains("192.168.1.8".parse().unwrap()));
        let v6: Net = "::1/128".parse().unwrap();
        assert!(v6.contains("::1".parse().unwrap()));
        assert!(!v6.contains("::2".parse().unwrap()));
    }

    #[test]
    fn a_bad_prefix_is_an_error() {
        assert!("10.0.0.0/33".parse::<Net>().is_err());
        assert!("::1/129".parse::<Net>().is_err());
        assert!("nope".parse::<Net>().is_err());
        assert!("10.0.0.0/x".parse::<Net>().is_err());
    }
}
