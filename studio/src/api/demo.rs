//! Sample answers so the flow can be walked through without a server.

use serde_json::{json, Value};

use super::ApiError;

/// The base that turns the demo on: `demo:` or `demo:offline`.
pub fn handles(base: &str) -> bool {
    base.starts_with("demo:")
}

/// The `data` of `path`, as the server would answer it.
pub fn data(base: &str, path: &str, body: Value) -> Result<Value, ApiError> {
    if base.contains("offline") {
        return Err(ApiError::Network(
            "The demo server is offline. Remove `offline` from the URL to bring it back.".into(),
        ));
    }

    match path {
        "/admin/health" => Ok(json!({ "version": "0.30.0-demo", "configured": false })),
        "/admin/auth/enroll" => Ok(json!({
            "device_id": "demo-device",
            "device_name": body.get("device_name").and_then(Value::as_str).unwrap_or("demo"),
        })),
        "/admin/auth/nonce" => Ok(json!({ "nonce": "demo-nonce", "expires_at": u64::MAX })),
        "/admin/auth/token" => Ok(json!({ "token": "demo-session", "expires_at": u64::MAX })),
        "/admin/collections" => Ok(json!({
            "collections": [
                {
                    "name": "posts",
                    "fields": [
                        { "name": "title", "kind": "text", "required": true },
                        { "name": "slug", "kind": "text", "required": true },
                        { "name": "body", "kind": "text", "required": false },
                        { "name": "published", "kind": "bool", "required": false },
                    ],
                },
                {
                    "name": "profiles",
                    "fields": [
                        { "name": "name", "kind": "text", "required": true },
                        { "name": "bio", "kind": "text", "required": false },
                    ],
                },
                {
                    "name": "events",
                    "fields": [
                        { "name": "name", "kind": "text", "required": true },
                        { "name": "at", "kind": "timestamp", "required": false },
                    ],
                },
            ],
        })),
        "/admin/logs" => Ok(json!({ "logs": sample_logs() })),
        other => Err(ApiError::Status {
            code: 404,
            message: format!("The demo server does not answer {other}."),
        }),
    }
}

fn sample_logs() -> Vec<Value> {
    let rows = [
        ("info", "GET", "/api/posts", 200, 4),
        ("info", "GET", "/api/posts?limit=20", 200, 6),
        ("warn", "POST", "/api/posts", 401, 2),
        ("info", "GET", "/api/profiles", 200, 5),
        ("error", "GET", "/api/events", 500, 31),
        ("info", "GET", "/api/health", 200, 1),
    ];
    let start = 1_764_000_000_000_u64;
    rows.iter()
        .enumerate()
        .map(|(i, (level, method, path, status, duration_ms))| {
            json!({
                "at_ms": start + i as u64 * 60_000,
                "level": level,
                "method": method,
                "path": path,
                "status": status,
                "duration_ms": duration_ms,
                "message": "",
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_demo_answers_every_route_the_app_calls() {
        for path in ["/admin/health", "/admin/collections", "/admin/logs"] {
            let data = data("demo:", path, json!({})).expect(path);
            assert!(data.is_object(), "{path} answered {data}");
        }
    }

    #[test]
    fn the_offline_demo_refuses() {
        let error = data("demo:offline", "/admin/health", json!({})).unwrap_err();
        assert!(matches!(error, ApiError::Network(_)), "{error:?}");
    }
}
