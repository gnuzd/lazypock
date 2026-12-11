use deadpool_postgres::{Manager, ManagerConfig, RecyclingMethod, Runtime};
use std::sync::Arc;
use std::time::Duration;
use tokio_postgres_rustls::MakeRustlsConnect;

use lazypock_core::{Config, Error, Result};

/// How long to wait for a free pooled connection before giving up.
pub const DEFAULT_ACQUIRE_TIMEOUT: Duration = Duration::from_secs(5);
/// How long to wait for a new connection to be established.
pub const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long an idle connection may stay in the pool.
pub const DEFAULT_RECYCLE_TIMEOUT: Duration = Duration::from_secs(30);

/// The `pg_notify` channel the change-event trigger publishes on.
pub const REALTIME_CHANNEL: &str = "lazypock_rt";

#[derive(Clone, Debug)]
pub struct DbOptions {
    pub pool_size: u32,
    /// Extra libpq connection options, e.g. `-c search_path=tenant`.
    pub options: Option<String>,
    /// How long to wait for a free connection.
    pub acquire_timeout: Duration,
}

impl Default for DbOptions {
    fn default() -> Self {
        Self {
            pool_size: 5,
            options: None,
            acquire_timeout: DEFAULT_ACQUIRE_TIMEOUT,
        }
    }
}

impl DbOptions {
    pub fn from_config(config: &Config) -> Self {
        Self {
            pool_size: config.pool_size,
            options: None,
            acquire_timeout: DEFAULT_ACQUIRE_TIMEOUT,
        }
    }
}

/// A pooled handle to a lazypock Postgres database.
///
/// With PgDog in front of Postgres, `LISTEN/NOTIFY` is handled natively by
/// PgDog in transaction mode, so no separate direct URL or dedicated TLS
/// connector is required.
#[derive(Clone)]
pub struct Db {
    pool: deadpool_postgres::Pool,
    /// The URL the pool connects to (the PgDog endpoint).
    url: String,
}

impl std::fmt::Debug for Db {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let status = self.pool.status();
        f.debug_struct("Db")
            .field("size", &status.size)
            .field("available", &status.available)
            .finish()
    }
}

impl Db {
    pub async fn connect(url: &str, options: &DbOptions) -> Result<Self> {
        let mut pg_config: tokio_postgres::Config = url
            .parse()
            .map_err(|err| Error::Config(format!("invalid database URL: {err}")))?;

        pg_config.application_name("lazypock");

        if let Some(extra) = &options.options {
            pg_config.options(extra);
        }

        let manager = Manager::from_config(
            pg_config,
            tls_connector()?,
            ManagerConfig {
                // `Fast` only checks the socket is open. `Clean` would DISCARD ALL,
                // which PgDog manages itself (it restores session state on checkout),
                // so `Fast` is the right choice here.
                recycling_method: RecyclingMethod::Fast,
            },
        );

        let pool = deadpool_postgres::Pool::builder(manager)
            .max_size(options.pool_size.max(1) as usize)
            .wait_timeout(Some(options.acquire_timeout))
            .create_timeout(Some(DEFAULT_CONNECT_TIMEOUT))
            .recycle_timeout(Some(DEFAULT_RECYCLE_TIMEOUT))
            .runtime(Runtime::Tokio1)
            .build()
            .map_err(|err| {
                Error::Internal(format!("failed to build the connection pool: {err}"))
            })?;

        let db = Self {
            pool,
            url: url.to_string(),
        };

        Ok(db)
    }

    /// Connect using the process configuration. Probes once, so a bad URL,
    /// wrong credentials or a dead network fail at boot rather than on the
    /// first request.
    pub async fn from_config(config: &Config) -> Result<Self> {
        let db = Self::connect(&config.database_url, &DbOptions::from_config(config)).await?;
        db.ping().await?;
        Ok(db)
    }
}

fn tls_connector() -> Result<MakeRustlsConnect> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    // shortcut: `ring` without post-quantum key exchange; rustls deprecates the
    // provider for that reason. Move to `rustls::crypto::aws_lc_rs` when TLS 1.3
    // hybrid key exchange to Postgres/PgDog matters.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cfg = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| Error::Config(format!("tls: {e}")))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(MakeRustlsConnect::new(cfg))
}

impl Db {
    /// URL the pool connects to (the PgDog endpoint).
    ///
    /// `LISTEN` uses this same endpoint: PgDog implements `LISTEN/NOTIFY`
    /// natively in transaction mode, so no separate direct PostgreSQL URL is
    /// required.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Listen until the session ends, calling `on_payload` for every
    /// notification on [`REALTIME_CHANNEL`].
    ///
    /// A listener cannot come from the pool: `LISTEN` is session state and the
    /// pool may hand its connection to someone else. The caller reconnects when
    /// this returns.
    pub async fn listen<F>(&self, mut on_payload: F) -> Result<()>
    where
        F: FnMut(&str),
    {
        let mut config: tokio_postgres::Config = self
            .url
            .parse()
            .map_err(|err| Error::Config(format!("invalid database URL: {err}")))?;
        config.application_name("lazypock-realtime");
        let (client, mut connection) = config
            .connect(tls_connector()?)
            .await
            .map_err(crate::error::pg_error)?;
        let listen_sql = format!("listen {REALTIME_CHANNEL}");
        let mut listen = std::pin::pin!(client.batch_execute(&listen_sql));
        let mut listening = false;
        loop {
            tokio::select! {
                // The connection future must run while LISTEN executes.
                result = &mut listen, if !listening => {
                    result.map_err(crate::error::pg_error)?;
                    listening = true;
                }
                message = std::future::poll_fn(|cx| connection.poll_message(cx)) => {
                    let Some(message) = message else {
                        return Ok(());
                    };
                    match message.map_err(crate::error::pg_error)? {
                        tokio_postgres::AsyncMessage::Notification(notification) => {
                            on_payload(notification.payload());
                        }
                        tokio_postgres::AsyncMessage::Notice(_) => {}
                        _ => {}
                    }
                }
            }
        }
    }

    /// Check out a connection.
    pub async fn conn(&self) -> Result<deadpool_postgres::Object> {
        use crate::error::PgExt;
        self.pool.get().await.pg()
    }

    /// Cheap round trip with a hard 2 s ceiling (for readiness probes and
    /// for validating connectivity at startup).
    pub async fn ping(&self) -> Result<()> {
        use crate::error::PgExt;
        let probe = async {
            let conn = self.conn().await?;
            conn.simple_query("SELECT 1").await.pg()?;
            Ok::<(), Error>(())
        };
        match tokio::time::timeout(Duration::from_secs(2), probe).await {
            Ok(r) => r,
            Err(_) => Err(Error::Database("ping timed out".into())),
        }
    }
}
