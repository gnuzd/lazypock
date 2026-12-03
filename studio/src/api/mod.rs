//! The superuser console's client for a lazypock server: gRPC-Web over `fetch`.
//!
//! Unary calls only. A request is one gRPC-Web frame around a protobuf
//! message; a response is a message frame followed by a trailer frame that
//! carries `grpc-status`/`grpc-message`.

pub mod demo;
pub mod proto;

use nsh_core::prelude::*;

use proto::Message;

/// The service prefix the admin API is mounted on.
const SERVICE: &str = "/lazypock.admin.v1.Admin/";

#[derive(Debug, Clone)]
pub enum ApiError {
    /// The server could not be reached at all.
    Network(String),
    /// The server answered with a failure.
    Status(String),
    /// The server answered with something this build cannot read.
    Decode(String),
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Network(why) => write!(f, "Could not reach the server: {why}"),
            Self::Status(why) => write!(f, "{why}"),
            Self::Decode(why) => write!(f, "Unexpected response: {why}"),
        }
    }
}

/// A lazypock server: its admin endpoint, and the session when signed in.
pub struct Conn {
    base: String,
    token: Option<String>,
}

impl Conn {
    pub fn new(base: impl Into<String>) -> Self {
        Self {
            base: base.into(),
            token: None,
        }
    }

    pub fn token(mut self, token: impl Into<String>) -> Self {
        self.token = Some(token.into());
        self
    }

    /// Where the method is called: the endpoint with any trailing slash
    /// dropped.
    fn url(&self, method: &str) -> String {
        format!("{}{SERVICE}{method}", self.base.trim_end_matches('/'))
    }

    pub async fn health(&self) -> Result<proto::Health, ApiError> {
        self.call("Health", &proto::Empty {}).await
    }

    pub async fn setup_superuser(&self, email: &str, password: &str) -> Result<proto::Token, ApiError> {
        let request = proto::Credentials {
            email: email.to_owned(),
            password: password.to_owned(),
        };
        self.call("SetupSuperuser", &request).await
    }

    pub async fn sign_in(&self, email: &str, password: &str) -> Result<proto::Token, ApiError> {
        let request = proto::Credentials {
            email: email.to_owned(),
            password: password.to_owned(),
        };
        self.call("SignIn", &request).await
    }

    pub async fn collections(&self) -> Result<proto::CollectionList, ApiError> {
        self.call("ListCollections", &proto::Empty {}).await
    }

    pub async fn logs(&self) -> Result<proto::LogList, ApiError> {
        self.call("ListLogs", &proto::Empty {}).await
    }

    async fn call<Req, Res>(&self, method: &str, request: &Req) -> Result<Res, ApiError>
    where
        Req: Message,
        Res: Message,
    {
        let request = request.encode();
        if let Some(name) = self.base.strip_prefix("demo:") {
            let body = demo::call(name, method, &request)?;
            return Res::decode(&body).map_err(ApiError::Decode);
        }

        let mut http = HttpRequest::post(self.url(method), frame(&request))
            .header("content-type", "application/grpc-web+proto")
            .header("x-grpc-web", "1")
            .header("accept", "application/grpc-web+proto");
        if let Some(token) = &self.token {
            http = http.header("authorization", format!("Bearer {token}"));
        }

        let response = fetch(http).await.map_err(ApiError::Network)?;
        let (message, status, detail) = unframe(&response.body)?;
        if !response.ok() && status.is_none() {
            return Err(ApiError::Status(format!("HTTP {}", response.status())));
        }
        if let Some(code) = status.filter(|code| *code != 0) {
            return Err(ApiError::Status(if detail.is_empty() {
                format!("The server refused the call (code {code}).")
            } else {
                detail
            }));
        }
        let bytes = message.ok_or_else(|| ApiError::Decode("the response carried no message".into()))?;
        Res::decode(&bytes).map_err(ApiError::Decode)
    }
}

/// One gRPC-Web frame: not compressed, then the length, then the message.
fn frame(message: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(message.len() + 5);
    bytes.push(0);
    bytes.extend_from_slice(&(message.len() as u32).to_be_bytes());
    bytes.extend_from_slice(message);
    bytes
}

/// The message of a response and its trailer's status (0 when the server sent
/// no trailer at all).
fn unframe(body: &[u8]) -> Result<(Option<Vec<u8>>, Option<u32>, String), ApiError> {
    let mut message = None;
    let mut status = None;
    let mut detail = String::new();
    let mut at = 0;

    while at + 5 <= body.len() {
        let flags = body[at];
        let length = u32::from_be_bytes([body[at + 1], body[at + 2], body[at + 3], body[at + 4]]) as usize;
        let start = at + 5;
        let end = start + length;
        if end > body.len() {
            return Err(ApiError::Decode("a frame ends past the response".into()));
        }
        let payload = &body[start..end];

        if flags & 0x80 != 0 {
            for line in String::from_utf8_lossy(payload).lines() {
                let line = line.trim_end_matches('\r');
                if let Some(value) = line.strip_prefix("grpc-status:") {
                    status = value.trim().parse().ok();
                } else if let Some(value) = line.strip_prefix("grpc-message:") {
                    detail = percent_decode(value.trim());
                }
            }
        } else if flags & 0x01 != 0 {
            return Err(ApiError::Decode("compressed responses are not supported".into()));
        } else {
            message = Some(payload.to_vec());
        }

        at = end;
    }

    if at != body.len() {
        return Err(ApiError::Decode("bytes left over after the last frame".into()));
    }
    Ok((message, status, detail))
}

/// `grpc-message` is percent-encoded: it travels in a header-like trailer.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let escape = bytes[at] == b'%'
            && at + 2 < bytes.len()
            && bytes[at + 1].is_ascii_hexdigit()
            && bytes[at + 2].is_ascii_hexdigit();
        if escape {
            let high = (bytes[at + 1] as char).to_digit(16).unwrap_or(0);
            let low = (bytes[at + 2] as char).to_digit(16).unwrap_or(0);
            out.push((high * 16 + low) as u8);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_carries_the_message_length() {
        assert_eq!(frame(&[1, 2, 3]), vec![0, 0, 0, 0, 3, 1, 2, 3]);
    }

    #[test]
    fn the_trailer_ends_a_clean_response() {
        let mut body = frame(&[0x0a, 0x01, b'x']);
        let trailer = b"grpc-status: 0\r\n";
        let mut header = vec![0x80];
        header.extend_from_slice(&(trailer.len() as u32).to_be_bytes());
        header.extend_from_slice(trailer);
        body.extend(header);

        let (message, status, detail) = unframe(&body).unwrap();
        assert_eq!(message, Some(vec![0x0a, 0x01, b'x']));
        assert_eq!(status, Some(0));
        assert!(detail.is_empty());
    }

    #[test]
    fn a_refusal_decodes_its_message() {
        let mut body = Vec::new();
        let trailer = b"grpc-status: 7\r\ngrpc-message: not%20signed%20in\r\n";
        body.push(0x80);
        body.extend_from_slice(&(trailer.len() as u32).to_be_bytes());
        body.extend_from_slice(trailer);

        let (message, status, detail) = unframe(&body).unwrap();
        assert!(message.is_none());
        assert_eq!(status, Some(7));
        assert_eq!(detail, "not signed in");
    }

    #[test]
    fn a_body_that_is_not_framed_is_an_error() {
        assert!(unframe(b"{\"error\":\"not found\"}").is_err());
        assert_eq!(percent_decode("a%20b"), "a b");
    }
}