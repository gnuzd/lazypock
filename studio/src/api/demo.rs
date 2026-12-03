//! A sample server, so the whole flow can be walked before one exists.
//!
//! A project whose URL is `demo:` talks to this module instead of the network;
//! `demo:offline` fails its health check so the failure path is walkable too.

use super::{ApiError, proto};
use proto::Message;

pub fn call(project: &str, method: &str, _request: &[u8]) -> Result<Vec<u8>, ApiError> {
    if project == "offline" {
        return Err(ApiError::Network(
            "The demo server is offline. Remove `offline` from the URL to bring it back.".into(),
        ));
    }

    match method {
        "Health" => Ok(proto::Health {
            version: "0.30.0-demo".into(),
            has_superuser: false,
            message: "OK".into(),
        }
        .encode()),
        "SetupSuperuser" | "SignIn" => Ok(proto::Token {
            token: "demo-session".into(),
        }
        .encode()),
        "ListCollections" => Ok(collections().encode()),
        "ListLogs" => Ok(logs().encode()),
        other => Err(ApiError::Status(format!("The demo server does not answer {other}."))),
    }
}

fn collections() -> proto::CollectionList {
    let field = |name: &str, kind: &str, required: bool| proto::Field {
        name: name.into(),
        kind: kind.into(),
        required,
    };
    proto::CollectionList {
        collections: vec![
            proto::Collection {
                name: "posts".into(),
                fields: vec![
                    field("title", "text", true),
                    field("slug", "text", true),
                    field("body", "text", false),
                    field("published", "bool", false),
                ],
            },
            proto::Collection {
                name: "profiles".into(),
                fields: vec![field("name", "text", true), field("bio", "text", false)],
            },
            proto::Collection {
                name: "events".into(),
                fields: vec![field("name", "text", true), field("at", "date", true)],
            },
        ],
    }
}

fn logs() -> proto::LogList {
    const MINUTE: u64 = 60_000;
    let start = 1_764_000_000_000 - 6 * MINUTE;
    let log = |index: u64, level: &str, method: &str, path: &str, status: u32| proto::Log {
        at_ms: start + index * MINUTE,
        level: level.into(),
        method: method.into(),
        path: path.into(),
        status,
        duration_ms: 4 + (index * 7) as u32,
        message: match status {
            200 => "OK".to_owned(),
            401 => "no session".to_owned(),
            404 => "no such collection".to_owned(),
            _ => "internal error".to_owned(),
        },
    };
    proto::LogList {
        logs: vec![
            log(0, "info", "GET", "/api/posts", 200),
            log(1, "info", "GET", "/api/posts?limit=20", 200),
            log(2, "warn", "POST", "/api/posts", 401),
            log(3, "info", "GET", "/api/profiles", 200),
            log(4, "error", "GET", "/api/events", 500),
            log(5, "info", "GET", "/api/health", 200),
        ],
    }
}