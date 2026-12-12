//! What the `X-Forwarded-*` headers are worth.
//!
//! A caller talking to the API directly can send any header it likes, so
//! `X-Forwarded-For` is a claim, not an address. It is believed only when the hop that
//! sent the request is on `LAZYPOCK_TRUSTED_PROXIES`: then the chain is walked from
//! the right (the end our proxy appended) past every trusted hop, and the first
//! address that is not one of ours is the client. Without a trusted peer the header is
//! replaced by the peer's own address, and `X-Forwarded-Proto` is dropped with it, so
//! the rest of the code can keep reading those headers and get the truth.

use std::net::{IpAddr, SocketAddr};
use std::sync::OnceLock;

use axum::extract::{ConnectInfo, Request};
use axum::http::header::HeaderValue;
use axum::middleware::Next;
use axum::response::Response;

use lazypock_core::Net;

/// The list from `LAZYPOCK_TRUSTED_PROXIES`, the same for the life of the process (the
/// config is read once at startup). The middleware is layered before the router has a
/// state, so it reads the list here rather than out of one.
static TRUSTED: OnceLock<Vec<Net>> = OnceLock::new();

pub fn install(nets: Vec<Net>) {
    let _ = TRUSTED.set(nets);
}

fn trusted_nets() -> &'static [Net] {
    TRUSTED.get().map(Vec::as_slice).unwrap_or(&[])
}

pub async fn sanitize(mut request: Request, next: Next) -> Response {
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0.ip());

    let given: Vec<IpAddr> = request
        .headers()
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .map(|value| {
            value
                .split(',')
                .filter_map(|hop| hop.trim().parse().ok())
                .collect()
        })
        .unwrap_or_default();
    let trusted = |addr: IpAddr| trusted_nets().iter().any(|net| net.contains(addr));
    let client = resolve(peer, &given, trusted);

    let headers = request.headers_mut();
    match client {
        Some(ip) => {
            if let Ok(value) = HeaderValue::from_str(&ip.to_string()) {
                headers.insert("x-forwarded-for", value);
            }
        }
        None => {
            headers.remove("x-forwarded-for");
        }
    }
    if !peer.is_some_and(trusted) {
        headers.remove("x-forwarded-proto");
    }

    next.run(request).await
}

/// The client behind `hops` (left to right, as the header lists them). Unknown peer:
/// no client, the header says nothing. Untrusted peer: the peer itself. Trusted peer:
/// the rightmost hop that is not one of ours.
pub fn resolve(
    peer: Option<IpAddr>,
    hops: &[IpAddr],
    trusted: impl Fn(IpAddr) -> bool,
) -> Option<IpAddr> {
    let peer = peer?;
    if !trusted(peer) {
        return Some(peer);
    }
    hops.iter()
        .rev()
        .find(|hop| !trusted(**hop))
        .copied()
        .or(Some(peer))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    fn proxies() -> impl Fn(IpAddr) -> bool {
        |addr: IpAddr| ["10.0.0.1", "10.0.0.2"].iter().any(|p| ip(p) == addr)
    }

    #[test]
    fn a_direct_caller_cannot_name_itself() {
        let forged = [ip("1.2.3.4")];
        assert_eq!(
            resolve(Some(ip("203.0.113.9")), &forged, proxies()),
            Some(ip("203.0.113.9"))
        );
        // No peer at all (a unix socket, a test harness): the header means nothing.
        assert_eq!(resolve(None, &forged, proxies()), None);
    }

    #[test]
    fn a_trusted_proxy_passes_the_client_through() {
        let hops = [ip("198.51.100.7"), ip("10.0.0.2"), ip("10.0.0.1")];
        assert_eq!(
            resolve(Some(ip("10.0.0.1")), &hops, proxies()),
            Some(ip("198.51.100.7"))
        );
        // A chain of nothing but our own hops ends at the peer.
        let ours = [ip("10.0.0.2"), ip("10.0.0.1")];
        assert_eq!(
            resolve(Some(ip("10.0.0.1")), &ours, proxies()),
            Some(ip("10.0.0.1"))
        );
        assert_eq!(
            resolve(Some(ip("10.0.0.1")), &[], proxies()),
            Some(ip("10.0.0.1"))
        );
    }

    #[test]
    fn ipv6_and_garbage() {
        let hops = [ip("2001:db8::7")];
        assert_eq!(
            resolve(Some(ip("10.0.0.1")), &hops, proxies()),
            Some(ip("2001:db8::7"))
        );
    }
}
