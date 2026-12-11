//! `/api/realtime`: server-sent change events.
//!
//! Subscribe with `GET /api/realtime?collection=posts,notes` and an optional
//! `connectionId`. The same id must be sent as `X-Connection-Id` on writes: the
//! writer's own stream skips its changes, while another device with a different
//! id receives them. Without a `collection` filter every enabled collection is
//! delivered.

use std::collections::HashSet;
use std::convert::Infallible;
use std::time::Duration;

use axum::Router;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::routing::get;
use futures_util::Stream;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::broadcast;

use lazypock_core::Error;

use crate::error::ApiResult;
use crate::state::AppState;

pub fn config(r: Router<AppState>) -> Router<AppState> {
    r.route("/api/realtime", get(stream))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RealtimeQuery {
    /// Comma-separated collection names; absent means all enabled collections.
    collection: Option<String>,
    /// EventSource cannot send headers, so SSE may pass the id here.
    connection_id: Option<String>,
}

async fn stream(
    State(state): State<AppState>,
    Query(query): Query<RealtimeQuery>,
    headers: HeaderMap,
) -> ApiResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    if !lazypock_db::settings::realtime_enabled(&state.db).await? {
        return Err(Error::Forbidden("realtime is disabled".into()).into());
    }

    let connection_id = crate::extract::connection_id(&headers)
        .filter(|id| !id.is_empty())
        .or(query.connection_id)
        .unwrap_or_default();
    let collections = query.collection.as_deref().map(|value| {
        value
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect::<HashSet<_>>()
    });

    let receiver = state.realtime.subscribe();
    let realtime = state.realtime.clone();
    let schemas = state.schemas.clone();
    let events = futures_util::stream::unfold(receiver, move |mut receiver| {
        let realtime = realtime.clone();
        let schemas = schemas.clone();
        let connection_id = connection_id.clone();
        let collections = collections.clone();
        async move {
            loop {
                if !realtime.enabled() {
                    return None;
                }
                let received = tokio::select! {
                    // Re-check the global switch even while no change arrives.
                    _ = tokio::time::sleep(Duration::from_secs(15)) => continue,
                    received = receiver.recv() => received,
                };
                if !realtime.enabled() {
                    return None;
                }
                match received {
                    Ok(change) => {
                        if !crate::realtime::interested(
                            &change,
                            &connection_id,
                            collections.as_ref(),
                        ) {
                            continue;
                        }
                        let Some(collection) = schemas.get(&change.collection) else {
                            continue;
                        };
                        if !collection.realtime_enabled() {
                            continue;
                        }
                        let mut data = json!({
                            "collection": change.collection,
                            "id": change.record_id,
                        });
                        if let Some(record) = change.record {
                            data["record"] = record;
                        }
                        let event = Event::default()
                            .id(change.id.to_string())
                            .event(change.op)
                            .data(data.to_string());
                        return Some((Ok(event), receiver));
                    }
                    Err(broadcast::error::RecvError::Lagged(skipped)) => {
                        tracing::warn!(skipped, "realtime subscriber lagged");
                    }
                    Err(broadcast::error::RecvError::Closed) => return None,
                }
            }
        }
    });

    Ok(Sse::new(events).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))))
}
