//! Sample answers so the flow can be walked through without a server.

use serde_json::{Value, json};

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
        "/api/collections" if body.get("name").is_some() => Ok(created_collection(&body)),
        "/api/collections" => Ok(sample_collections()),
        "/admin/logs" => Ok(json!({ "logs": sample_logs() })),
        other => Err(ApiError::Status {
            code: 404,
            message: format!("The demo server does not answer {other}."),
        }),
    }
}

/// One field, in the shape `to_admin_json` gives it.
fn field(id: &str, name: &str, ty: &str, required: bool) -> Value {
    json!({ "id": id, "name": name, "type": ty, "required": required, "system": false, "hidden": false })
}

/// `id`, `created` and `updated`, which every collection table has.
fn system_fields() -> Vec<Value> {
    [
        ("id", "text"),
        ("created", "autodate"),
        ("updated", "autodate"),
    ]
    .iter()
    .map(|(name, ty)| {
        json!({
            "id": format!("system_{name}"), "name": name, "type": ty,
            "required": true, "system": true, "hidden": false,
        })
    })
    .collect()
}

fn sample_collection(name: &str, fields: &[(&str, &str, bool)]) -> Value {
    let mut all = system_fields();
    all.extend(fields.iter().map(|(field_name, ty, required)| {
        field(
            &format!("demo_{name}_{field_name}"),
            field_name,
            ty,
            *required,
        )
    }));
    json!({ "id": format!("demo_{name}"), "name": name, "type": "base", "fields": all })
}

/// A collection `POST /api/collections` just made, as the database returns it.
fn created_collection(body: &Value) -> Value {
    let name = body.get("name").and_then(Value::as_str).unwrap_or_default();
    let ty = body.get("type").and_then(Value::as_str).unwrap_or("base");
    let mut fields = system_fields();
    for (index, declared) in body
        .get("fields")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        let Some(field_name) = declared.get("name").and_then(Value::as_str) else {
            continue;
        };
        fields.push(json!({
            "id": format!("demo_{name}_{index}"),
            "name": field_name,
            "type": declared.get("type").and_then(Value::as_str).unwrap_or("text"),
            "required": declared.get("required").and_then(Value::as_bool).unwrap_or(false),
            "unique": declared.get("unique").and_then(Value::as_bool).unwrap_or(false),
            "system": false,
            "hidden": false,
        }));
    }
    json!({ "id": format!("demo_{name}"), "name": name, "type": ty, "fields": fields })
}

fn sample_collections() -> Value {
    let items = vec![
        sample_collection(
            "posts",
            &[
                ("title", "text", true),
                ("slug", "text", true),
                ("body", "text", false),
                ("published", "bool", false),
            ],
        ),
        sample_collection(
            "profiles",
            &[("name", "text", true), ("bio", "text", false)],
        ),
        sample_collection("events", &[("name", "text", true), ("at", "date", false)]),
    ];
    let total = items.len();
    json!({ "page": 1, "perPage": total, "totalItems": total, "items": items })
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
        for path in ["/admin/health", "/api/collections", "/admin/logs"] {
            let data = data("demo:", path, json!({})).expect(path);
            assert!(data.is_object(), "{path} answered {data}");
        }
    }

    #[test]
    fn the_sample_collections_decode_in_the_apis_shape() {
        use crate::api::types::CollectionList;
        let list: CollectionList =
            serde_json::from_value(data("demo:", "/api/collections", json!({})).expect("the list"))
                .expect("the sample is what the api returns");
        assert_eq!(list.items.len(), 3);
        assert_eq!(list.items[0].name, "posts");
        // The three built-ins and the four the sample declares.
        assert_eq!(list.items[0].fields.len(), 7);
        assert!(list.items[0].fields[0].system);
        assert_eq!(list.items[0].fields[3].ty, "text");
    }

    #[test]
    fn a_created_collection_comes_back_as_the_api_returns_it() {
        use crate::api::types::Collection;
        let value = data(
            "demo:",
            "/api/collections",
            json!({
                "name": "notes",
                "type": "base",
                "fields": [
                    { "name": "title", "type": "text", "required": true, "unique": true },
                    { "name": "body", "type": "text", "required": false, "unique": false },
                ],
            }),
        )
        .expect("the demo creates it");
        let collection: Collection =
            serde_json::from_value(value).expect("the created collection is what the api returns");
        assert_eq!(collection.name, "notes");
        // The three built-ins and the two the request declares.
        assert_eq!(collection.fields.len(), 5);
        assert_eq!(collection.fields[3].name, "title");
        assert!(collection.fields[3].required);
    }

    #[test]
    fn the_offline_demo_refuses() {
        let error = data("demo:offline", "/admin/health", json!({})).unwrap_err();
        assert!(matches!(error, ApiError::Network(_)), "{error:?}");
    }
}
