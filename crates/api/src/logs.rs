//! Records one `_logs` row per handled `/api/*` request, after the response.
//!
//! The insert runs detached: a log row is never a reason for a request to wait or
//! fail. The health probe is skipped because it runs continuously and would bury
//! everything else.

use std::net::SocketAddr;
use std::time::Instant;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::header;
use axum::middleware::Next;
use axum::response::Response;
use lazypock_db::logs::{self, NewLog};

use crate::state::AppState;

pub async fn record(
    State(state): State<AppState>,
    peer: ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path().to_string();
    if !path.starts_with("/api/") || path == "/api/health" {
        return next.run(request).await;
    }

    let started = Instant::now();
    let method = request.method().to_string();
    // shortcut: the socket address is logged, so behind a reverse proxy every row
    // shows the proxy. Trust `X-Forwarded-For` only from a configured proxy before
    // a public deployment.
    let ip = Some(peer.0.ip().to_string());
    let user_agent = header_string(&request, header::USER_AGENT);
    let referer = header_string(&request, header::REFERER);
    let collection = collection_from_path(&path);

    let response = next.run(request).await;
    let entry = NewLog {
        method,
        path,
        status: response.status().as_u16() as i32,
        duration_ms: started.elapsed().as_secs_f64() * 1_000.0,
        ip,
        user_agent,
        referer,
        collection,
    };

    let db = state.db.clone();
    let feed = state.log_feed.clone();
    tokio::spawn(async move {
        match logs::insert(&db, &entry).await {
            Ok(row) => {
                // No watcher is normal: `send` only fails when nobody listens.
                let _ = feed.send(row);
            }
            Err(error) => tracing::warn!(%error, "could not record a request log"),
        }
    });

    response
}

fn header_string(request: &Request, name: header::HeaderName) -> Option<String> {
    request
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

/// The collection a records path addresses.
fn collection_from_path(path: &str) -> Option<String> {
    let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    match segments.as_slice() {
        ["api", "collections", collection, ..] if !collection.is_empty() => {
            Some((*collection).to_string())
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_collection_comes_from_the_records_path() {
        assert_eq!(
            collection_from_path("/api/collections/posts/records"),
            Some("posts".to_string())
        );
        assert_eq!(
            collection_from_path("/api/collections/posts/records/abc"),
            Some("posts".to_string())
        );
        assert_eq!(collection_from_path("/api/collections"), None);
        assert_eq!(collection_from_path("/api/files"), None);
    }
}
