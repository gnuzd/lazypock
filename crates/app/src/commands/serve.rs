use crate::shutdown;
use lazypock_api::{AppState, auth::Auth, router};
use lazypock_core::{Config, Error, Result};

pub async fn run(config: Config) -> Result<()> {
    let addr = config.client_addr();

    let auth = Auth::load(config.state_file.clone())?;
    match auth.setup_token() {
        Some(token) => tracing::warn!(
            %token,
            file = %config.state_file.display(),
            "no device is enrolled yet — enroll the studio with this one-time setup token"
        ),
        None => tracing::info!(devices = auth.device_count(), "device authentication ready"),
    }

    let state = AppState::new(config, auth);
    let app = router().with_state(state);

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|err| Error::Internal(format!("failed to bind {addr}: {err}")))?;

    tracing::info!(%addr, "listening");

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown::signal())
    .await
    .map_err(|err| Error::Internal(format!("server error: {err}")))?;

    Ok(())
}
