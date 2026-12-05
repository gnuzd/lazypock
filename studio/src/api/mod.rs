//! The studio's REST client for the lazypock admin API.

pub mod demo;
pub mod types;

use std::fmt::{self, Display};

use nsh_core::prelude::*;
use serde::de::DeserializeOwned;
use serde_json::Value;

use types::{
    Collection, CollectionList, Device, Health, LogList, NewCollection, Nonce, Session,
    SessionRequest,
};

/// What went wrong with a call, in words a screen can show as they are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApiError {
    /// The server could not be reached at all.
    Network(String),
    /// The server answered, and refused: its status and its message.
    Status { code: u16, message: String },
    /// The server answered something this call does not understand.
    Decode(String),
}

impl ApiError {
    /// Whether the refusal was the session being gone or expired.
    pub fn is_expired_session(&self) -> bool {
        matches!(self, Self::Status { code: 401, .. })
    }
}

impl Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network(why) => write!(f, "Could not reach the server: {why}"),
            Self::Status { message, .. } => write!(f, "{message}"),
            Self::Decode(why) => write!(f, "Unexpected response: {why}"),
        }
    }
}

/// One answer from the server, however it arrived.
struct Reply {
    status: u16,
    /// Whether the body was the API's `{"code","message","data"}` envelope.
    envelope: bool,
    message: String,
    data: Value,
}

impl Reply {
    /// An HTTP answer: the API's `{code,message,data}` envelope, or a route that
    /// answers its payload bare (`/api/collections`).
    fn http(status: u16, body: &str) -> Reply {
        match serde_json::from_str::<Value>(body) {
            Ok(Value::Object(mut map)) if map.contains_key("code") => Reply {
                status,
                envelope: true,
                message: map
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                data: map.remove("data").unwrap_or(Value::Null),
            },
            // Not enveloped: the whole body is the payload.
            Ok(data) => Reply {
                status,
                envelope: false,
                message: String::new(),
                data,
            },
            Err(_) => Reply {
                status,
                envelope: false,
                message: String::new(),
                data: Value::Null,
            },
        }
    }

    /// The payload, or why the call failed.
    fn data<T: DeserializeOwned>(self) -> Result<T, ApiError> {
        if !(200..300).contains(&self.status) {
            return Err(self.refusal());
        }
        serde_json::from_value(self.data).map_err(|why| ApiError::Decode(why.to_string()))
    }

    fn refusal(self) -> ApiError {
        if !self.envelope && self.data.is_null() {
            ApiError::Decode(format!(
                "The server answered {} and its body was not JSON.",
                self.status
            ))
        } else if !self.envelope || self.message.is_empty() {
            ApiError::Status {
                code: self.status,
                message: format!("The server answered {}.", self.status),
            }
        } else {
            ApiError::Status {
                code: self.status,
                message: self.message,
            }
        }
    }
}

/// A server the app is talking to, with or without a session.
#[derive(Clone, Debug)]
pub struct Conn {
    base: String,
    token: Option<String>,
}

impl Conn {
    pub fn new(base: impl Into<String>) -> Self {
        Conn {
            base: base.into(),
            token: None,
        }
    }

    /// Attaches the session a sign-in earned.
    pub fn token(mut self, token: impl Into<String>) -> Self {
        self.token = Some(token.into());
        self
    }

    /// The absolute url of `path`.
    pub fn url(&self, path: &str) -> String {
        format!("{}{}", self.base.trim_end_matches('/'), path)
    }

    pub async fn health(&self) -> Result<Health, ApiError> {
        self.data("/admin/health", None).await
    }

    /// Enrols this device with a one-time setup token.
    pub async fn enroll(
        &self,
        setup_token: &str,
        public_key: &str,
        device_name: &str,
    ) -> Result<Device, ApiError> {
        let body = serde_json::json!({
            "setup_token": setup_token,
            "public_key": public_key,
            "device_name": device_name,
        });
        self.data("/admin/auth/enroll", Some(body)).await
    }

    /// The nonce to sign for `device_id`.
    pub async fn nonce(&self, device_id: &str) -> Result<Nonce, ApiError> {
        let body = serde_json::json!({ "device_id": device_id });
        self.data("/admin/auth/nonce", Some(body)).await
    }

    /// Exchanges a signed nonce for a short session.
    pub async fn session(&self, request: &SessionRequest) -> Result<Session, ApiError> {
        let body =
            serde_json::to_value(request).map_err(|why| ApiError::Decode(why.to_string()))?;
        self.data("/admin/auth/token", Some(body)).await
    }

    pub async fn collections(&self) -> Result<CollectionList, ApiError> {
        self.data("/api/collections", None).await
    }

    /// Creates a collection; the server answers it as the list would.
    pub async fn create_collection(
        &self,
        collection: &NewCollection,
    ) -> Result<Collection, ApiError> {
        let body =
            serde_json::to_value(collection).map_err(|why| ApiError::Decode(why.to_string()))?;
        self.data("/api/collections", Some(body)).await
    }

    pub async fn logs(&self) -> Result<LogList, ApiError> {
        self.data("/admin/logs", None).await
    }

    /// The `data` of `path`, from the sample server or over HTTP.
    async fn data<T: DeserializeOwned>(
        &self,
        path: &str,
        body: Option<Value>,
    ) -> Result<T, ApiError> {
        if demo::handles(&self.base) {
            let data = demo::data(&self.base, path, body.unwrap_or(Value::Null))?;
            return serde_json::from_value(data).map_err(|why| ApiError::Decode(why.to_string()));
        }

        let url = self.url(path);
        let request = match body {
            Some(body) => HttpRequest::post(
                url,
                serde_json::to_vec(&body).map_err(|why| ApiError::Decode(why.to_string()))?,
            ),
            None => HttpRequest::get(url),
        };
        let mut request = match &self.token {
            Some(token) => request.header("authorization", format!("Bearer {token}")),
            None => request,
        };

        request = request.header("content-type", "application/json");

        let response = fetch(request).await.map_err(ApiError::Network)?;
        Reply::http(response.status(), &response.text()).data()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_base_and_a_path_make_one_url() {
        assert_eq!(
            Conn::new("https://host:7700").url("/admin/health"),
            "https://host:7700/admin/health"
        );
        assert_eq!(
            Conn::new("https://host:7700/").url("/admin/health"),
            "https://host:7700/admin/health"
        );
    }

    #[test]
    fn a_refusal_keeps_the_servers_message() {
        let reply = Reply::http(401, r#"{"code":401,"message":"unknown device","data":{}}"#);
        let error = reply.data::<Health>().unwrap_err();
        assert_eq!(error.to_string(), "unknown device");
    }

    #[test]
    fn a_body_that_is_not_json_names_the_status() {
        let reply = Reply::http(502, "<html>bad gateway</html>");
        let error = reply.data::<Health>().unwrap_err();
        assert!(matches!(error, ApiError::Decode(_)), "{error}");
        assert!(error.to_string().contains("502"), "{error}");
    }

    #[test]
    fn a_missing_field_is_a_decode_error() {
        let reply = Reply::http(200, r#"{"code":200,"message":"OK","data":{"version":"1"}}"#);
        assert!(matches!(reply.data::<Health>(), Err(ApiError::Decode(_))));
    }

    #[test]
    fn a_bare_page_is_not_mistaken_for_an_empty_envelope() {
        let reply = Reply::http(
            200,
            r#"{"page":1,"perPage":1,"totalItems":1,"items":[{"name":"notes","fields":[]}]}"#,
        );
        let list = reply
            .data::<types::CollectionList>()
            .expect("the page decodes");
        assert_eq!(list.items[0].name, "notes");
    }

    #[test]
    fn the_sample_server_answers_every_route_the_pages_call() {
        for path in [
            "/admin/health",
            "/api/collections",
            "/admin/logs",
            "/admin/auth/nonce",
            "/admin/auth/token",
            "/admin/auth/enroll",
        ] {
            assert!(
                demo::data("demo:", path, serde_json::json!({ "device_name": "x" })).is_ok(),
                "{path}"
            );
        }
    }
}
