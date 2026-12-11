//! Sign in with Google or GitHub.
//!
//! Two requests: the app sends the browser to `auth-oauth2/{provider}`, the provider
//! sends it back to `/api/oauth2/{provider}/callback`, and this server answers with a
//! redirect to the app carrying the session in the URL *fragment* — a fragment never
//! reaches a server, so the token stays out of logs and `Referer`.
//!
//! The flow is authorization-code with PKCE. The `state` the provider echoes back is
//! looked up in `_auth_origins`, which is also where the app origin and the verifier
//! wait between the two requests: nothing in the callback is trusted from the query.
//!
//! The app origin must be one the CORS setting allows — the same list decides who may
//! receive a session.

use std::time::Duration;

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use lazypock_core::Error;
use lazypock_db::{Collection, auth as db_auth, oauth as db_oauth, records, settings};
use rand_core::{OsRng, RngCore};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{challenge, collection, mint_session};
use crate::error::ApiResult;
use crate::state::AppState;

/// The four addresses of a provider. An app registration supplies only the id and
/// the secret, so these are part of the code the same way the TOTP parameters are.
struct Endpoints {
    authorize: &'static str,
    token: &'static str,
    profile: &'static str,
    scope: &'static str,
}

fn endpoints(provider: &str) -> Option<Endpoints> {
    match provider {
        "google" => Some(Endpoints {
            authorize: "https://accounts.google.com/o/oauth2/v2/auth",
            token: "https://oauth2.googleapis.com/token",
            profile: "https://openidconnect.googleapis.com/v1/userinfo",
            scope: "openid email",
        }),
        "github" => Some(Endpoints {
            authorize: "https://github.com/login/oauth/authorize",
            token: "https://github.com/login/oauth/access_token",
            profile: "https://api.github.com/user",
            scope: "read:user user:email",
        }),
        _ => None,
    }
}

pub fn config(r: Router<AppState>) -> Router<AppState> {
    r.route(
        "/api/collections/{collection}/auth-oauth2/{provider}",
        get(start),
    )
    .route("/api/oauth2/{provider}/callback", get(callback))
}

#[derive(Deserialize)]
struct StartQuery {
    /// Where the browser lands with the session; must be an allowed app origin.
    redirect: String,
}

/// Send the browser to the provider's consent screen.
async fn start(
    State(state): State<AppState>,
    Path((name, provider)): Path<(String, String)>,
    Query(query): Query<StartQuery>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let c = collection(&state, &name)?;
    let endpoints = endpoints(&provider)
        .ok_or_else(|| Error::BadRequest(format!("unknown OAuth2 provider {provider:?}")))?;
    let configured = settings::oauth2(&state.db).await?;
    let config = configured
        .provider(&provider)
        .ok_or_else(|| Error::BadRequest(format!("the {provider} sign-in is not configured")))?;
    let origin = query.redirect.trim();
    if !state.cors.allows(origin) {
        return Err(Error::BadRequest("the app origin is not allowed".into()).into());
    }

    // Two secrets: the `state` the provider echoes back, and the PKCE verifier.
    // Both live in `_auth_origins` until the callback spends them.
    let state_token = nonce();
    let verifier = nonce();
    db_oauth::start_flow(
        &state.db,
        &c.id,
        &super::session::hash(&state_token),
        &json!({ "provider": provider, "verifier": verifier, "origin": origin }),
    )
    .await?;

    let redirect_uri = format!("{}/api/oauth2/{provider}/callback", base_url(&headers));
    let url = format!(
        "{}?{}",
        endpoints.authorize,
        [
            ("client_id", config.client_id.as_str()),
            ("redirect_uri", redirect_uri.as_str()),
            ("response_type", "code"),
            ("scope", endpoints.scope),
            ("state", state_token.as_str()),
            (
                "code_challenge",
                super::totp::encode_component(&pkce_challenge(&verifier)).as_str(),
            ),
            ("code_challenge_method", "S256"),
        ]
        .iter()
        .map(|(key, value)| format!("{key}={}", super::totp::encode_component(value)))
        .collect::<Vec<_>>()
        .join("&")
    );
    Ok((StatusCode::FOUND, [(header::LOCATION, url)]).into_response())
}

#[derive(Deserialize)]
struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

/// The provider's answer. Whatever happens, the browser is sent back to the app
/// origin that started the flow; the outcome rides in the fragment.
async fn callback(
    State(state): State<AppState>,
    Path(provider): Path<String>,
    Query(query): Query<CallbackQuery>,
    headers: HeaderMap,
) -> Response {
    let Some(state_token) = query.state.as_deref() else {
        return plain(StatusCode::BAD_REQUEST, "the sign-in is missing its state");
    };
    let (collection_ref, flow) =
        match db_oauth::take_flow(&state.db, &super::session::hash(state_token)).await {
            Ok(Some(flow)) => flow,
            Ok(None) => {
                return plain(
                    StatusCode::BAD_REQUEST,
                    "this sign-in has expired; start again",
                );
            }
            Err(e) => return plain(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
        };
    let Some(origin) = flow["origin"].as_str().map(str::to_string) else {
        return plain(
            StatusCode::BAD_REQUEST,
            "this sign-in is malformed; start again",
        );
    };

    if let Some(description) = query
        .error_description
        .as_deref()
        .or(query.error.as_deref())
    {
        return back(&origin, ("error", description));
    }
    let Some(code) = query.code.as_deref() else {
        return back(&origin, ("error", "the provider did not send a code"));
    };
    if flow["provider"].as_str() != Some(provider.as_str()) {
        return back(&origin, ("error", "this sign-in is for another provider"));
    }
    let verifier = flow["verifier"].as_str().unwrap_or_default().to_string();

    match finish(
        &state,
        &collection_ref,
        &provider,
        &verifier,
        code,
        &headers,
    )
    .await
    {
        Ok(Redirect::Token(token)) => back(&origin, ("auth", &token)),
        Ok(Redirect::Challenge(token)) => back(&origin, ("mfa", &token)),
        Err(e) => back(&origin, ("error", &e.0.to_string())),
    }
}

enum Redirect {
    Token(String),
    Challenge(String),
}

/// From a provider code to our own session: exchange, read the profile, find or
/// create the record, link the identity.
async fn finish(
    state: &AppState,
    collection_ref: &str,
    provider: &str,
    verifier: &str,
    code: &str,
    headers: &HeaderMap,
) -> ApiResult<Redirect> {
    let c = state
        .schemas
        .get_by_id(collection_ref)
        .ok_or_else(|| Error::BadRequest("the collection of this sign-in is gone".into()))?;
    let endpoints = endpoints(provider)
        .ok_or_else(|| Error::BadRequest(format!("unknown OAuth2 provider {provider:?}")))?;
    let config = settings::oauth2(&state.db)
        .await?
        .provider(provider)
        .ok_or_else(|| Error::BadRequest(format!("the {provider} sign-in is not configured")))?
        .clone();

    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| Error::Internal(e.to_string()))?;
    let redirect_uri = format!("{}/api/oauth2/{provider}/callback", base_url(headers));
    let token = exchange(&http, &endpoints, &config, code, verifier, &redirect_uri).await?;
    let identity = profile(&http, provider, &token).await?;

    let Some(user_id) = identify(state, &c, provider, &identity).await? else {
        return Err(Error::BadRequest("the provider did not share an email address".into()).into());
    };
    let ip = super::session::client_ip(headers);
    match challenge(state, &c, &user_id).await? {
        Some(token) => Ok(Redirect::Challenge(token)),
        None => Ok(Redirect::Token(
            mint_session(state, &c, &user_id, ip.as_deref(), headers).await?,
        )),
    }
}

/// The record this identity signs in to: the one it is already linked to, the one
/// holding its email, or a new one. The link is written either way.
async fn identify(
    state: &AppState,
    c: &Collection,
    provider: &str,
    identity: &Identity,
) -> ApiResult<Option<String>> {
    if let Some(id) = db_oauth::linked(&state.db, &c.id, provider, &identity.id).await? {
        return Ok(Some(id));
    }
    let conn = state.db.conn().await?;
    let existing = match identity.email.as_deref() {
        Some(email) => db_auth::find_by_email(&**conn, c, email)
            .await?
            .map(|(id, _)| id),
        None => None,
    };
    drop(conn);

    let id = match existing {
        Some(id) => id,
        None => {
            // No password: this account signs in through the provider until someone
            // sets one. `create` runs as the owner and skips `createRule`, because
            // the provider (not an anonymous request) is the one vouching here.
            let body = match &identity.email {
                Some(email) => json!({ "email": email, "emailVisibility": true }),
                None => json!({}),
            };
            let mut conn = state.db.conn().await?;
            let tx = conn
                .transaction()
                .await
                .map_err(lazypock_db::error::pg_error)?;
            let created = records::create(&state.db, &tx, c, &body, &[]).await;
            match created {
                Ok(record) => {
                    tx.commit().await.map_err(lazypock_db::error::pg_error)?;
                    record["id"].as_str().unwrap_or_default().to_string()
                }
                Err(e) => {
                    // Two callbacks racing to create the same account: the unique
                    // email index rejects one, and the loser finds the winner.
                    tx.rollback().await.ok();
                    let Some(email) = identity.email.as_deref() else {
                        return Err(e.into());
                    };
                    let conn = state.db.conn().await?;
                    match db_auth::find_by_email(&**conn, c, email).await? {
                        Some((id, _)) => id,
                        None => return Err(e.into()),
                    }
                }
            }
        }
    };
    db_oauth::link(&state.db, &c.id, provider, &identity.id, &id).await?;
    Ok(Some(id))
}

struct Identity {
    /// The provider's own stable id: `sub` or the numeric `id`.
    id: String,
    email: Option<String>,
}

async fn exchange(
    http: &reqwest::Client,
    endpoints: &Endpoints,
    config: &settings::ProviderSettings,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
) -> lazypock_core::Result<String> {
    let form = [
        ("grant_type", "authorization_code"),
        ("code", code),
        ("client_id", config.client_id.as_str()),
        ("client_secret", config.client_secret.as_str()),
        ("redirect_uri", redirect_uri),
        ("code_verifier", verifier),
    ];
    let reply = http
        .post(endpoints.token)
        .header(header::ACCEPT, "application/json")
        .form(&form)
        .send()
        .await
        .map_err(|e| Error::BadRequest(format!("could not reach the provider: {e}")))?;
    let body: Value = parse(reply).await?;
    body["access_token"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| {
            let reason = body["error_description"]
                .as_str()
                .or(body["error"].as_str())
                .unwrap_or("no access token");
            Error::BadRequest(format!("the provider refused the sign-in: {reason}"))
        })
}

async fn profile(
    http: &reqwest::Client,
    provider: &str,
    token: &str,
) -> lazypock_core::Result<Identity> {
    let endpoints = endpoints(provider)
        .ok_or_else(|| Error::BadRequest(format!("unknown OAuth2 provider {provider:?}")))?;
    let body = get_json(http, endpoints.profile, token).await?;
    match provider {
        "google" => Ok(Identity {
            id: text(&body["sub"]),
            email: non_empty(&body["email"]),
        }),
        // GitHub hides the address unless it is public, and only the emails endpoint
        // tells which one is verified. An account without one cannot be matched, so
        // it is turned away rather than created without an email.
        _ => {
            let mut email = non_empty(&body["email"]);
            if email.is_none() {
                let emails = get_json(http, "https://api.github.com/user/emails", token).await?;
                email = emails.as_array().and_then(|rows| {
                    let pick = rows.iter().find(|row| {
                        row["primary"].as_bool() == Some(true)
                            && row["verified"].as_bool() == Some(true)
                    })?;
                    non_empty(&pick["email"])
                });
            }
            Ok(Identity {
                id: text(&body["id"]),
                email,
            })
        }
    }
}

async fn get_json(http: &reqwest::Client, url: &str, token: &str) -> lazypock_core::Result<Value> {
    let reply = http
        .get(url)
        .header(header::ACCEPT, "application/json")
        // GitHub refuses a request without one.
        .header(header::USER_AGENT, "lazypock")
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| Error::BadRequest(format!("could not reach the provider: {e}")))?;
    parse(reply).await
}

/// The body as JSON. `reqwest`'s own `json` feature is off: these are three calls.
async fn parse(reply: reqwest::Response) -> lazypock_core::Result<Value> {
    let text = reply
        .text()
        .await
        .map_err(|e| Error::BadRequest(format!("the provider answered with garbage: {e}")))?;
    serde_json::from_str(&text)
        .map_err(|e| Error::BadRequest(format!("the provider answered with garbage: {e}")))
}

fn text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn non_empty(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// The server's public address, for the `redirect_uri` the provider registered.
fn base_url(headers: &HeaderMap) -> String {
    let scheme = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("http");
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("127.0.0.1:8000");
    format!("{scheme}://{host}")
}

/// Send the browser back to the app with the outcome in the fragment: `auth=<token>`
/// for a session, `mfa=<token>` for the second-factor challenge, `error=<message>`
/// otherwise. A fragment never reaches a server, so the token stays out of logs.
fn back(origin: &str, outcome: (&str, &str)) -> Response {
    let (key, value) = outcome;
    let url = format!("{origin}#{key}={}", super::totp::encode_component(value));
    (StatusCode::FOUND, [(header::LOCATION, url)]).into_response()
}

fn plain(status: StatusCode, message: &str) -> Response {
    (status, message.to_string()).into_response()
}

/// 32 random bytes as 64 hex characters: the `state` and the PKCE verifier.
fn nonce() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// `base64url(sha256(verifier))`, the `code_challenge` for PKCE S256.
fn pkce_challenge(verifier: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(verifier.as_bytes());
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in digest.chunks(3) {
        let mut buffer = [0u8; 3];
        buffer[..chunk.len()].copy_from_slice(chunk);
        let value = u32::from_be_bytes([0, buffer[0], buffer[1], buffer[2]]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(alphabet[((value >> (18 - 6 * i)) & 0x3f) as usize] as char);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 7636 appendix B.
    #[test]
    fn pkce_matches_the_rfc_example() {
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    fn location(response: &Response) -> String {
        response
            .headers()
            .get(header::LOCATION)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string()
    }

    #[test]
    fn the_outcome_lands_in_the_fragment_not_the_query() {
        let location = location(&back("https://app.example.com", ("auth", "lzu_abc")));
        assert_eq!(location, "https://app.example.com#auth=lzu_abc");
    }

    #[test]
    fn an_error_is_encoded_for_the_fragment() {
        let location = location(&back("https://app.example.com", ("error", "no code given")));
        assert!(location.ends_with("#error=no%20code%20given"), "{location}");
    }
}
