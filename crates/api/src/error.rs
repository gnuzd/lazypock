//! API errors → HTTP responses.
//!
//! One error type end to end: `lazypock_core::Error`. `IntoResponse` (axum) cannot be
//! implemented for it here (orphan rule), so `ApiError` is a thin newtype.
//!
//! Body: `{"code": <status>, "message": "...", "data": {}}`, the same keys as
//! `/api/health`. 5xx never exposes the message (core's `Error` is a plain String and
//! can name hosts or SQL); it is logged and replaced.

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use lazypock_core::Error;
use serde_json::json;

#[derive(Debug)]
pub struct ApiError(pub Error);

pub type ApiResult<T> = std::result::Result<T, ApiError>;

impl From<Error> for ApiError {
    fn from(e: Error) -> Self {
        ApiError(e)
    }
}

impl From<JsonRejection> for ApiError {
    fn from(_: JsonRejection) -> Self {
        ApiError(Error::BadRequest(
            "the request body is not valid JSON".into(),
        ))
    }
}

impl From<QueryRejection> for ApiError {
    fn from(_: QueryRejection) -> Self {
        ApiError(Error::BadRequest("the query string is not valid".into()))
    }
}

impl From<PathRejection> for ApiError {
    fn from(_: PathRejection) -> Self {
        ApiError(Error::BadRequest("the request path is not valid".into()))
    }
}

pub fn envelope(code: u16, message: &str) -> serde_json::Value {
    json!({ "code": code, "message": message, "data": {} })
}

/// A successful response with a payload, in the same envelope as an error.
pub fn ok(data: serde_json::Value) -> Json<serde_json::Value> {
    Json(json!({ "code": 200, "message": "OK", "data": data }))
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let code = self.0.status_code();
        let status = StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let message = if code >= 500 {
            tracing::error!(error = %self.0, "request failed");
            "internal server error".to_string()
        } else {
            self.0.to_string()
        };
        let mut response = (status, Json(envelope(code, &message))).into_response();
        if code == 401 {
            response
                .headers_mut()
                .insert("www-authenticate", "Bearer".parse().expect("static header"));
        }
        response
    }
}

/// 429 with `Retry-After` (core's `Error` has no variant for it).
pub fn too_many_requests(retry_after_secs: u64, message: &str) -> Response {
    let mut r = (StatusCode::TOO_MANY_REQUESTS, Json(envelope(429, message))).into_response();
    if let Ok(v) = retry_after_secs.to_string().parse() {
        r.headers_mut().insert("retry-after", v);
    }
    r
}

/// The fallback for unknown routes.
pub async fn not_found() -> ApiError {
    ApiError(Error::NotFound("route".into()))
}
