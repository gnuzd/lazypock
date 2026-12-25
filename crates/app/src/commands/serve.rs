use crate::shutdown;
use lazypock_api::{AppState, device::Auth, router};
use lazypock_core::{Config, Error, Result};
use lazypock_db::{Db, SchemaStore, migrate};
use lazypock_grpc::{StudioSvc, pb::studio_server::StudioServer};
use tonic::transport::Server;

pub async fn run(config: Config) -> Result<()> {
    // `client_addr` is the loopback form, for probes and logs; binding it would
    // leave the API unreachable from outside the container.
    let addr = config.listen_addr;
    let grpc_addr = config.grpc_addr;

    let auth = Auth::load(config.state_file.clone())?;
    // Read it now (loading may mint it), print it once the server is up.
    let setup_token = auth.setup_token();
    let state_file = config.state_file.display().to_string();
    if setup_token.is_none() {
        tracing::info!(devices = auth.device_count(), "device authentication ready");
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

    // A token in a log is a token anyone who can read the log can spend, and this
    // server is reachable: say so before the first mail goes out unsent.
    let smtp = lazypock_db::settings::mail(&db).await?;
    let mail_off = !smtp.smtp_enabled || smtp.host.trim().is_empty();
    if mail_off && !addr.ip().is_loopback() && !lazypock_api::auth::mail::dev_log_auth_mail() {
        tracing::warn!(
            %addr,
            "SMTP mail is off and this server is not loopback: reset and sign-in mails \
             will not be delivered; set LAZYPOCK_DEV_LOG_AUTH_MAIL=true to log their \
             bodies on a development machine"
        );
    }

    let state = AppState::new(config, auth, db, schemas);
    // Deleting a file only queues its bytes; nothing else drains that queue.
    tokio::spawn(reap_bytes(state.clone()));
    tokio::spawn(purge_logs(state.clone()));
    tokio::spawn(run_crons(state.clone()));
    state
        .realtime
        .set_enabled(lazypock_db::settings::realtime_enabled(&state.db).await?);
    // The configured list seeds it; a saved one wins.
    state
        .cors
        .load(&state.db, &state.config.auth.allowed_origins)
        .await?;
    // Same for storage: the setting wins over the directory the server was
    // started with.
    lazypock_api::storage::load(&state.db, &state.files, &state.config.files_dir).await?;
    // And the event hooks: a deploy is stored, so it survives a restart.
    state.hooks.load(&state.db).await?;
    tokio::spawn(state.realtime.clone().listen(state.db.clone()));
    let grpc_state = state.clone();
    let app =
        router(&state.cors)
            .with_state(state.clone())
            .layer(axum::middleware::from_fn_with_state(
                state,
                lazypock_api::logs::record,
            ));

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|err| Error::Internal(format!("failed to bind {addr}: {err}")))?;

    tracing::info!(%addr, %grpc_addr, "listening");

    if let Some(token) = setup_token {
        // Plain stderr, not `tracing`: in JSON logs the banner is one escaped line
        // and the token is hard to copy out of it.
        eprintln!(
            "\n  no device is enrolled yet\n\n  Enroll the studio with this one-time setup token:\n\n    {token}\n\n  It is spent on first use and never printed again. It is kept in {state_file}.\n"
        );
    }

    let http = tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .with_graceful_shutdown(shutdown::signal())
        .await
        .map_err(|err| Error::Internal(format!("http server error: {err}")))
    });

    // A file travels in one message, so the 4 MiB default is not enough.
    let limit = lazypock_api::files::MAX_UPLOAD + 4096;
    let grpc = Server::builder()
        .add_service(StudioServer::new(StudioSvc::new(grpc_state)).max_decoding_message_size(limit))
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

/// Removes the bytes of files whose rows are already gone, every half minute.
async fn reap_bytes(state: AppState) {
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(30));
    loop {
        tick.tick().await;
        match lazypock_api::files::reap(&state).await {
            Ok(removed) if removed > 0 => tracing::info!(removed, "file bytes deleted"),
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "could not drain the file deletion queue"),
        }
    }
}

/// Applies the configured log retention at startup and then hourly.
async fn purge_logs(state: AppState) {
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(60 * 60));
    loop {
        tick.tick().await;
        // The change log only backs live subscribers, so a day is plenty.
        match state.db.conn().await {
            Ok(conn) => match conn
                .execute(
                    "delete from _rt_log where created < now() - interval '1 day'",
                    &[],
                )
                .await
            {
                Ok(removed) if removed > 0 => {
                    tracing::info!(removed, "realtime change log purged")
                }
                Ok(_) => {}
                Err(error) => tracing::warn!(%error, "could not purge the realtime change log"),
            },
            Err(error) => tracing::warn!(%error, "could not purge the realtime change log"),
        }
        match lazypock_db::auth::purge_expired(&state.db).await {
            Ok(removed) if removed > 0 => {
                tracing::info!(removed, "expired sessions and tokens purged")
            }
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "could not purge expired sessions"),
        }
        match lazypock_db::logs::retention(&state.db).await {
            Ok(Some(days)) => match lazypock_db::logs::purge(&state.db, Some(days)).await {
                Ok(removed) if removed > 0 => {
                    tracing::info!(removed, days, "request logs purged")
                }
                Ok(_) => {}
                Err(error) => tracing::warn!(%error, "could not purge request logs"),
            },
            Ok(None) => {}
            Err(error) => tracing::warn!(%error, "could not read the log retention"),
        }
    }
}

/// Fires the cron jobs that are due, every twenty seconds.
///
/// The claim and the run are separate: this loop only moves schedules forward and
/// hands the job to `crons::run_due`, which records the outcome.
async fn run_crons(state: AppState) {
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(20));
    loop {
        tick.tick().await;
        match lazypock_api::crons::run_due(&state, lazypock_api::crons::BATCH).await {
            Ok(ran) if ran > 0 => tracing::info!(ran, "cron jobs fired"),
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "could not run the due cron jobs"),
        }
        match state.plugins.run_due_crons().await {
            Ok(ran) if ran > 0 => tracing::info!(ran, "plugin cron jobs fired"),
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "could not run plugin cron jobs"),
        }
    }
}
