use crate::shutdown;
use lazypock_api::{AppState, auth::Auth, router};
use lazypock_core::{Config, Error, Result};
use lazypock_db::{Db, SchemaStore, migrate};
use lazypock_grpc::{StudioSvc, pb::studio_server::StudioServer};
use tonic::transport::Server;

pub async fn run(config: Config) -> Result<()> {
    let addr = config.client_addr();
    let grpc_addr = config.grpc_addr;

    let auth = Auth::load(config.state_file.clone())?;
    match auth.setup_token() {
        Some(token) => tracing::warn!(
            %token,
            file = %config.state_file.display(),
            "no device is enrolled yet — enroll the studio with this one-time setup token"
        ),
        None => tracing::info!(devices = auth.device_count(), "device authentication ready"),
    }

    // Probes the database, applies pending migrations, then loads the schema.
    // All three must succeed: serving requests against a half-migrated database
    // is worse than not starting.
    let db = Db::from_config(&config).await?;
    tracing::info!(database = %config.redacted_database_url(), "database ready");
    let report = migrate::run(&db, migrate::SYSTEM).await?;
    if !report.applied.is_empty() {
        tracing::info!(applied = ?report.applied, "migrations applied");
    }

    let schemas = SchemaStore::new(db.clone());
    let collections = schemas.reload().await?;
    tracing::info!(collections, "schema loaded");

    let state = AppState::new(config, auth, db, schemas);
    let grpc_state = state.clone();
    let app = router().with_state(state);

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|err| Error::Internal(format!("failed to bind {addr}: {err}")))?;

    tracing::info!(%addr, %grpc_addr, "listening");

    let http = tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .with_graceful_shutdown(shutdown::signal())
        .await
        .map_err(|err| Error::Internal(format!("http server error: {err}")))
    });

    let grpc = Server::builder()
        .add_service(StudioServer::new(StudioSvc::new(grpc_state)))
        .serve_with_shutdown(grpc_addr, shutdown::signal());

    tokio::select! {
        result = http => {
            result
                .map_err(|err| Error::Internal(format!("http task failed: {err}")))??;
        }
        result = grpc => {
            result.map_err(|err| Error::Internal(format!("grpc server error: {err}")))?;
        }
    }

    Ok(())
}
