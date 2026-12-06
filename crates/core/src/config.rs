use std::{env, net::SocketAddr, path::PathBuf};

use crate::error::{Error, Result};
use crate::log::{LogFormat, LogLevel};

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

        Ok(Self {
            listen_addr,
            grpc_addr,
            database_url,
            pool_size,
            state_file,
            files_dir,
            log_level,
            log_format,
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
