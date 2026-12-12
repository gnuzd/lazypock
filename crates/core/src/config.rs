use std::{env, net::SocketAddr, path::PathBuf};

use crate::error::{Error, Result};
use crate::log::{LogFormat, LogLevel};
use crate::net::Net;

/// Upper bound for `pool_size`; the reference deployment keeps a pool per node
/// small, because PgDog holds the connections to Postgres.
pub const MAX_POOL_SIZE: u32 = 64;

#[derive(Debug, Clone)]
pub struct Config {
    pub listen_addr: SocketAddr,

    /// Where the Studio app's gRPC service listens.
    pub grpc_addr: SocketAddr,

    /// Postgres (or PgDog) connection string.
    pub database_url: String,

    /// Connections this node keeps in its own pool.
    pub pool_size: u32,

    /// Where the enrolled device keys and the one-time setup token are kept.
    pub state_file: PathBuf,

    /// Where uploaded files are stored (`/api/files`). Local disk only for now.
    pub files_dir: PathBuf,

    pub log_level: LogLevel,
    pub log_format: LogFormat,

    /// End-user auth: sessions, browser origins.
    pub auth: AuthConfig,
}

/// End-user auth settings. The defaults are a working single node on localhost.
#[derive(Debug, Clone)]
pub struct AuthConfig {
    /// How long a sign-in lasts before the client has to sign in again. Sliding: it
    /// restarts on use.
    pub session_ttl_days: u64,

    /// How long one sign-in can be kept alive by refreshing, in days. A session that
    /// keeps being used still dies at this age. `0` removes the ceiling.
    pub session_max_days: u64,

    /// The proxies whose `X-Forwarded-For` is believed, as addresses or CIDRs. Empty
    /// by default: a direct caller can send any header it likes, so nothing in one is
    /// believed until the hop that sent it is on this list.
    pub trusted_proxies: Vec<Net>,

    /// Browser origins allowed to call the API. Anything else is refused, and a
    /// cookie-authenticated write needs its own origin on this list (that is the
    /// CSRF check: a cross-site page cannot forge the header).
    pub allowed_origins: Vec<String>,
}

impl Default for AuthConfig {
    fn default() -> Self {
        AuthConfig {
            session_ttl_days: 30,
            session_max_days: 90,
            trusted_proxies: Vec::new(),
            allowed_origins: vec![
                "http://localhost:1420".to_string(),
                "http://localhost:5173".to_string(),
            ],
        }
    }
}

impl AuthConfig {
    fn from_env() -> Result<Self> {
        let default = AuthConfig::default();

        let session_ttl_days = match env::var("LAZYPOCK_SESSION_TTL_DAYS") {
            Ok(v) => match v.trim().parse::<u64>() {
                Ok(days) if days >= 1 => days,
                _ => {
                    return Err(Error::Config(format!(
                        "LAZYPOCK_SESSION_TTL_DAYS must be a whole number of days, got {v:?}"
                    )));
                }
            },
            Err(_) => default.session_ttl_days,
        };

        // Unlike the idle timeout, zero is a meaningful value here: no ceiling.
        let session_max_days = match env::var("LAZYPOCK_SESSION_MAX_DAYS") {
            Ok(v) => match v.trim().parse::<u64>() {
                Ok(days) => days,
                _ => {
                    return Err(Error::Config(format!(
                        "LAZYPOCK_SESSION_MAX_DAYS must be a whole number of days, \
                         or 0 for no limit, got {v:?}"
                    )));
                }
            },
            Err(_) => default.session_max_days,
        };

        let trusted_proxies = match env::var("LAZYPOCK_TRUSTED_PROXIES") {
            Ok(v) => {
                let mut nets = Vec::new();
                for item in v.split(',').map(str::trim).filter(|i| !i.is_empty()) {
                    nets.push(item.parse::<Net>().map_err(|_| {
                        Error::Config(format!(
                            "LAZYPOCK_TRUSTED_PROXIES takes addresses or CIDRs, \
                             comma-separated; {item:?} is neither"
                        ))
                    })?);
                }
                nets
            }
            Err(_) => default.trusted_proxies,
        };

        let allowed_origins = match env::var("LAZYPOCK_ALLOWED_ORIGINS") {
            Ok(v) => v
                .split(',')
                .map(str::trim)
                .filter(|o| !o.is_empty())
                .map(str::to_owned)
                .collect(),
            Err(_) => default.allowed_origins,
        };

        Ok(AuthConfig {
            session_ttl_days,
            session_max_days,
            trusted_proxies,
            allowed_origins,
        })
    }

    /// Whether a browser `Origin` may call the API.
    pub fn allows_origin(&self, origin: &str) -> bool {
        self.allowed_origins
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(origin))
    }
}

impl Config {
    pub fn form_env() -> Result<Self> {
        dotenvy::dotenv().ok();

        let listen_addr = env::var("LAZYPOCK_LISTEN_ADDR")
            .unwrap_or_else(|_| "0.0.0.0:8000".to_string())
            .parse()
            .map_err(|e| Error::Config(format!("invalid HTTP_ADDR: {e}")))?;

        let grpc_addr = env::var("LAZYPOCK_GRPC_ADDR")
            .unwrap_or_else(|_| "0.0.0.0:7700".to_string())
            .parse()
            .map_err(|e| Error::Config(format!("invalid GRPC_ADDR: {e}")))?;

        let state_file = env::var("LAZYPOCK_STATE_FILE")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("lazypock-state.json"));

        let files_dir = env::var("LAZYPOCK_FILES_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("files"));

        let database_url = env::var("LAZYPOCK_DATABASE_URL")
            .map_err(|_| Error::Config("LAZYPOCK_DATABASE_URL is required".to_string()))?;

        let pool_size = env::var("LAZYPOCK_POOL_SIZE")
            .unwrap_or_else(|_| "5".to_string())
            .parse()
            .map_err(|e| {
                Error::Config(format!(
                    "LAZYPOCK_POOL_SIZE must be between 1 and {MAX_POOL_SIZE}, got {e}"
                ))
            })?;

        let log_level = LogLevel::from_env().map_err(Error::Config)?;
        let log_format = LogFormat::from_env().map_err(Error::Config)?;
        let auth = AuthConfig::from_env()?;

        Ok(Self {
            listen_addr,
            grpc_addr,
            database_url,
            pool_size,
            state_file,
            files_dir,
            log_level,
            log_format,
            auth,
        })
    }

    pub fn redacted_database_url(&self) -> String {
        redact_database_url(&self.database_url)
    }

    pub fn client_addr(&self) -> SocketAddr {
        local_addr(self.listen_addr)
    }

    pub fn grpc_client_addr(&self) -> SocketAddr {
        local_addr(self.grpc_addr)
    }
}

/// A server bound to `0.0.0.0` is reachable at loopback; probes and logs use that.
fn local_addr(addr: SocketAddr) -> SocketAddr {
    if addr.ip().is_unspecified() {
        let host = match addr {
            SocketAddr::V4(_) => std::net::Ipv4Addr::LOCALHOST.into(),
            SocketAddr::V6(_) => std::net::Ipv6Addr::LOCALHOST.into(),
        };
        SocketAddr::new(host, addr.port())
    } else {
        addr
    }
}

/// `postgresql://user:secret@host/db` → `postgresql://user:***@host/db`, so a
/// connection string can be logged. Anything not in that shape is returned
/// unchanged rather than guessed at.
pub fn redact_database_url(url: &str) -> String {
    let Some(scheme_end) = url.find("://") else {
        return url.to_string();
    };
    let (scheme, rest) = url.split_at(scheme_end + 3);
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(authority_end);
    // The last '@' separates credentials from the host, so passwords that
    // contain '@' are still redacted correctly.
    let Some(at) = authority.rfind('@') else {
        return url.to_string();
    };
    let (credentials, host) = authority.split_at(at + 1);
    let Some(colon) = credentials.find(':') else {
        return url.to_string();
    };
    let user = &credentials[..colon];
    format!("{scheme}{user}:***@{host}{tail}")
}
