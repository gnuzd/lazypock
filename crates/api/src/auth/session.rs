//! Session tokens: how they are minted, stored, and carried.
//!
//! The token is 32 random bytes with a prefix, so it is recognisable in a log and
//! distinguishable from a device token (which is bare hex and lives in memory). The
//! server stores only SHA-256 of it: a database dump does not hand out sessions.
//!
//! It travels in the `Authorization: Bearer` header (apps) or in a cookie (browser).
//! A cookie-authenticated write also has to pass [`origin_allowed`]: the browser
//! always sends `Origin` on a cross-site write and a page cannot forge it, so that is
//! the whole CSRF defence.

use axum::http::{HeaderMap, Method, header};
use rand_core::{OsRng, RngCore};
use sha2::{Digest, Sha256};

use lazypock_core::AuthConfig;

/// Marks a token as an end-user session token.
pub const PREFIX: &str = "lzu_";
/// The cookie a browser client keeps its session in.
pub const COOKIE: &str = "lazypock_session";

/// A fresh opaque token: `prefix` plus 64 hex characters.
pub fn token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    format!("{PREFIX}{}", hex::encode(bytes))
}

/// A sign-in code: 12 uppercase hex characters (48 bits), short enough to type from
/// an email and long enough that guessing it online is hopeless.
pub fn code() -> String {
    let mut bytes = [0u8; 6];
    OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes).to_uppercase()
}

/// What is stored at rest, and what the `_sessions`/`_otps` lookup uses.
pub fn hash(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A rotation family id: every session descended from one sign-in shares it.
pub fn family() -> String {
    let mut bytes = [0u8; 16];
    OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

/// Where the caller's token came from. A cookie means a browser, which changes what
/// a write has to prove.
#[derive(Clone, Debug)]
pub struct Credentials {
    pub token: String,
    pub from_cookie: bool,
}

/// The token the caller presented, if any.
pub fn credentials(headers: &HeaderMap) -> Option<Credentials> {
    if let Some(value) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        && let Some(token) = value.strip_prefix("Bearer ").map(str::trim)
        && token.starts_with(PREFIX)
    {
        return Some(Credentials {
            token: token.to_string(),
            from_cookie: false,
        });
    }
    let cookie = headers.get(header::COOKIE)?.to_str().ok()?;
    for pair in cookie.split(';') {
        if let Some((name, value)) = pair.split_once('=')
            && name.trim() == COOKIE
            && value.trim().starts_with(PREFIX)
        {
            return Some(Credentials {
                token: value.trim().to_string(),
                from_cookie: true,
            });
        }
    }
    None
}

/// A cookie-authenticated write is only accepted from an origin we allow.
pub fn origin_allowed(headers: &HeaderMap, config: &AuthConfig) -> bool {
    headers
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|origin| config.allows_origin(origin))
}

/// `Set-Cookie` for a fresh session. `Secure` costs nothing over plain HTTP and is
/// required the moment the deployment has TLS, so it is added when the request came
/// over HTTPS.
pub fn cookie(token: &str, ttl_secs: i64, secure: bool) -> String {
    format!(
        "{COOKIE}={token}; Path=/; Max-Age={ttl_secs}; HttpOnly; SameSite=Lax{}",
        if secure { "; Secure" } else { "" }
    )
}

/// `Set-Cookie` that forgets the session.
pub fn clear_cookie(secure: bool) -> String {
    format!(
        "{COOKIE}=; Path=/; Max-Age=0; HttpOnly; SameSite=Lax{}",
        if secure { "; Secure" } else { "" }
    )
}

/// Whether the request reached us over TLS (directly or through a proxy).
pub fn is_secure(headers: &HeaderMap) -> bool {
    headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|proto| proto.eq_ignore_ascii_case("https"))
}

/// The client's address as the proxy saw it, for the session row. Informational: a
/// direct caller can send anything, so nothing is authorised by this.
pub fn client_ip(headers: &HeaderMap) -> Option<String> {
    let forwarded = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .map(str::trim)
        .filter(|v| !v.is_empty())?;
    Some(forwarded.to_string())
}

/// Whether a method changes state (and so must survive [`origin_allowed`]).
pub fn is_write(method: &Method) -> bool {
    !matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn a_token_is_prefixed_and_hashes_to_something_else() {
        let t = token();
        assert!(t.starts_with(PREFIX));
        assert_eq!(hash(&t).len(), 64);
        assert_ne!(hash(&t), t);
        assert_ne!(token(), token());
    }

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(
                axum::http::HeaderName::from_bytes(k.as_bytes()).unwrap(),
                HeaderValue::from_str(v).unwrap(),
            );
        }
        h
    }

    #[test]
    fn a_token_is_read_from_either_carrier() {
        let t = token();
        let bearer = headers(&[("authorization", &format!("Bearer {t}"))]);
        assert_eq!(credentials(&bearer).unwrap().token, t);
        assert!(!credentials(&bearer).unwrap().from_cookie);

        let cookie = headers(&[("cookie", &format!("other=1; {COOKIE}={t}"))]);
        assert_eq!(credentials(&cookie).unwrap().token, t);
        assert!(credentials(&cookie).unwrap().from_cookie);

        // A device token (bare hex) is not a user session token.
        let device = headers(&[("authorization", "Bearer 00112233")]);
        assert!(credentials(&device).is_none());
        assert!(credentials(&HeaderMap::new()).is_none());
    }

    #[test]
    fn only_a_listed_origin_may_write_with_a_cookie() {
        let config = AuthConfig {
            allowed_origins: vec!["http://localhost:1420".into()],
            ..Default::default()
        };
        assert!(origin_allowed(
            &headers(&[("origin", "http://localhost:1420")]),
            &config
        ));
        assert!(!origin_allowed(
            &headers(&[("origin", "https://evil.test")]),
            &config
        ));
        assert!(!origin_allowed(&HeaderMap::new(), &config));
    }
}
