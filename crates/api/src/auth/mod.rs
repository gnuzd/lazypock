//! End-user auth: email + password or a mailed code, sessions, and the other
//! email-token flows.
//!
//! This is deliberately *not* [`crate::device`], which authenticates the studio's
//! enrolled key over a nonce signature. The two share nothing: a device token lives in
//! memory and lasts minutes, a user session lives in `_sessions` and lasts days.
//!
//! Sign-in is the only place a password is checked, and the only way a session is
//! minted. Sign-up is not an endpoint: it is a `create` on an auth collection with a
//! `password` field, so `createRule` decides who may register (see
//! [`crate::routes::records`]).
//!
//! Sessions are opaque tokens. The database stores SHA-256 of the token, never the
//! token, and a browser also gets it as an `HttpOnly` cookie so a page script cannot
//! read it. `auth-refresh` rotates the token within the same family, so a stolen copy
//! is worth exactly one request.
//!
//! Mail is optional: with SMTP off in Studio the token is logged (development).

pub mod limit;
pub mod mail;
pub mod oauth2;
pub mod password;
pub mod session;
pub mod totp;

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::Deserialize;
use serde_json::{Value, json};

use lazypock_core::{AuthConfig, Error};
use lazypock_db::Collection;
use lazypock_db::auth as db_auth;
use lazypock_db::mfa as db_mfa;
use lazypock_db::records;

use crate::error::{ApiResult, ok, too_many_requests};
use crate::extract::{Caller, User};
use crate::state::AppState;

/// How long a verification or reset token stays good for.
const OTP_TTL_HOURS: i64 = 24;
/// How long a sign-in code stays good for: short, because it is typed off a screen.
const CODE_TTL_SECS: i64 = 15 * 60;
/// How long a checked password may wait for its second factor.
const MFA_TTL_SECS: i64 = 5 * 60;
/// What this server calls itself in an authenticator app.
const ISSUER: &str = "lazypock";

pub fn config(r: Router<AppState>) -> Router<AppState> {
    let r = r.merge(oauth2::config(Router::new()));
    r.route(
        "/api/collections/{collection}/auth-with-password",
        post(with_password),
    )
    .route(
        "/api/collections/{collection}/auth-request-otp",
        post(request_otp),
    )
    .route(
        "/api/collections/{collection}/auth-with-otp",
        post(with_otp),
    )
    .route(
        "/api/collections/{collection}/auth-mfa-enroll",
        post(mfa_enroll),
    )
    .route(
        "/api/collections/{collection}/auth-mfa-confirm",
        post(mfa_confirm),
    )
    .route(
        "/api/collections/{collection}/auth-mfa-disable",
        post(mfa_disable),
    )
    .route(
        "/api/collections/{collection}/auth-with-mfa",
        post(with_mfa),
    )
    .route("/api/collections/{collection}/auth-refresh", post(refresh))
    .route(
        "/api/collections/{collection}/auth-sign-out",
        post(sign_out),
    )
    .route("/api/collections/{collection}/auth-session", get(current))
    .route(
        "/api/collections/{collection}/auth-request-verification",
        post(request_verification),
    )
    .route(
        "/api/collections/{collection}/auth-confirm-verification",
        post(confirm_verification),
    )
    .route(
        "/api/collections/{collection}/auth-request-password-reset",
        post(request_password_reset),
    )
    .route(
        "/api/collections/{collection}/auth-confirm-password-reset",
        post(confirm_password_reset),
    )
}

/// A session lasts as long as configured; also read by the sliding window in
/// [`crate::extract::session_of`].
pub(crate) fn ttl(config: &AuthConfig) -> i64 {
    (config.session_ttl_days as i64) * 24 * 3600
}

/// The absolute age a session family may reach, in days; `0` means no ceiling.
pub(crate) fn max_days(config: &AuthConfig) -> i64 {
    config.session_max_days as i64
}

/// The auth collection behind a path segment. A base collection has no end users, so
/// every route here answers the same 404 as an unknown name.
fn collection(state: &AppState, name: &str) -> ApiResult<Arc<Collection>> {
    let c = state
        .schemas
        .get(name)
        .ok_or_else(|| Error::NotFound(format!("collection {name:?}")))?;
    if !c.ty.is_auth() {
        return Err(Error::NotFound(format!("collection {name:?} has no end users")).into());
    }
    Ok(c)
}

/// The record as the owner reads it: the body of every successful auth response, with
/// credentials already omitted by the column list.
async fn record(state: &AppState, c: &Collection, id: &str) -> ApiResult<Value> {
    let conn = state.db.conn().await?;
    Ok(records::view(&**conn, c, id)
        .await?
        .ok_or_else(|| Error::NotFound(format!("record {id:?} does not exist")))?)
}

fn user_agent(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
}

/// `{token, record}`, plus the cookie a browser client keeps.
fn signed_in(state: &AppState, token: &str, record: Value, headers: &HeaderMap) -> Response {
    let mut response = ok(json!({ "token": token, "record": record })).into_response();
    let cookie = session::cookie(token, ttl(&state.config.auth), session::is_secure(headers));
    response
        .headers_mut()
        .insert(header::SET_COOKIE, parse_header(&cookie));
    response
}

/// A value we build ourselves: it is header-safe unless a configured origin or cookie
/// name contains control characters, which the parse would reject.
fn parse_header(value: &str) -> header::HeaderValue {
    header::HeaderValue::from_str(value).unwrap_or_else(|_| header::HeaderValue::from_static(""))
}

#[derive(Deserialize)]
struct PasswordSignIn {
    /// PocketBase calls it `identity`; older clients call it `email`.
    #[serde(default)]
    identity: String,
    #[serde(default)]
    email: String,
    password: String,
}

/// Sign in with an email and a password.
async fn with_password(
    State(state): State<AppState>,
    Path(name): Path<String>,
    headers: HeaderMap,
    axum::Json(body): axum::Json<PasswordSignIn>,
) -> ApiResult<Response> {
    let c = collection(&state, &name)?;
    let identity = if body.identity.trim().is_empty() {
        body.email.trim().to_string()
    } else {
        body.identity.trim().to_string()
    };
    if identity.is_empty() {
        return Err(Error::BadRequest("an email (identity) is required".into()).into());
    }

    let ip = session::client_ip(&headers);
    if let Err(retry) = state.limits.check(&identity, ip.as_deref()) {
        return Ok(too_many_requests(
            retry,
            "too many sign-in attempts; try again later",
        ));
    }
    // Over the ceiling is not a password: refuse it before argon2 spends anything.
    if body.password.chars().count() > password::MAX_LEN {
        return Err(Error::Unauthorized("invalid email or password".into()).into());
    }

    // An unknown email and a wrong password must cost the same and say the same.
    let found = {
        let conn = state.db.conn().await?;
        db_auth::find_by_email(&**conn, &c, &identity).await?
    };
    let (id, matched, upgraded) = match found {
        Some((id, stored)) if !stored.is_empty() => {
            let (matched, upgraded) =
                password::verify_upgrading(body.password.clone(), stored).await;
            (Some(id), matched, upgraded)
        }
        _ => {
            password::verify_dummy(body.password.clone()).await;
            (None, false, None)
        }
    };
    let Some(id) = id.filter(|_| matched) else {
        return Err(Error::Unauthorized("invalid email or password".into()).into());
    };
    if let Some(hash) = upgraded {
        // A hash made with weaker parameters is replaced now that the password is known.
        db_auth::store_password_hash(&state.db, &c, &id, &hash).await?;
    }
    state.limits.forgive(&identity);

    after_first_factor(&state, &c, &id, ip.as_deref(), &headers).await
}

/// Mint a session and answer with the token, the record, and the cookie.
async fn sign_in(
    state: &AppState,
    c: &Collection,
    id: &str,
    ip: Option<&str>,
    headers: &HeaderMap,
) -> ApiResult<Response> {
    let token = mint_session(state, c, id, ip, headers).await?;
    let record = record(state, c, id).await?;
    Ok(signed_in(state, &token, record, headers))
}

/// Mint the session and hand back its token, for a caller that answers with
/// something other than this module's JSON (the OAuth2 callback redirects).
async fn mint_session(
    state: &AppState,
    c: &Collection,
    id: &str,
    ip: Option<&str>,
    headers: &HeaderMap,
) -> ApiResult<String> {
    let token = session::token();
    db_auth::issue_session(
        &state.db,
        &c.id,
        id,
        &session::hash(&token),
        &session::family(),
        ttl(&state.config.auth),
        ip,
        user_agent(headers).as_deref(),
    )
    .await?;
    Ok(token)
}

/// Trade a live session for a fresh token in the same family.
async fn refresh(
    State(state): State<AppState>,
    Path(name): Path<String>,
    caller: Caller,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let c = collection(&state, &name)?;
    let user = own_account(&caller, &c)?;

    let token = session::token();
    let rotated = db_auth::rotate_session(
        &state.db,
        &user.token_hash,
        &session::hash(&token),
        ttl(&state.config.auth),
        max_days(&state.config.auth),
    )
    .await?;
    let Some(row) = rotated else {
        return Err(Error::Unauthorized("the session has expired; sign in again".into()).into());
    };

    let record = record(&state, &c, &row.record_id).await?;
    Ok(signed_in(&state, &token, record, &headers))
}

/// Sign out. Always 204, even when the token was already dead: the cookie is cleared
/// either way, and a failed sign-out must not keep the browser holding a token.
async fn sign_out(
    State(state): State<AppState>,
    Path(name): Path<String>,
    caller: Caller,
    headers: HeaderMap,
) -> ApiResult<Response> {
    collection(&state, &name)?;
    if let Some(user) = caller.user() {
        db_auth::revoke_session(&state.db, &user.token_hash).await?;
    }
    let mut response = StatusCode::NO_CONTENT.into_response();
    let cookie = session::clear_cookie(session::is_secure(&headers));
    response
        .headers_mut()
        .insert(header::SET_COOKIE, parse_header(&cookie));
    Ok(response)
}

/// The signed-in record, for a client that reloaded and still has its token.
async fn current(
    State(state): State<AppState>,
    Path(name): Path<String>,
    caller: Caller,
) -> ApiResult<axum::Json<Value>> {
    let c = collection(&state, &name)?;
    let user = own_account(&caller, &c)?;
    Ok(ok(json!({ "record": user.record })))
}

/// The signed-in user, if this request has one for *this* collection.
fn own_account<'a>(caller: &'a Caller, c: &Collection) -> ApiResult<&'a User> {
    match caller.user() {
        Some(user) if user.collection.id == c.id => Ok(user),
        _ => Err(Error::Unauthorized("sign in to this collection first".into()).into()),
    }
}

#[derive(Deserialize)]
struct OtpSignIn {
    #[serde(default)]
    email: String,
    code: String,
}

/// Mail a sign-in code. The answer never says whether the address exists: 204 either
/// way, so this cannot be used to enumerate accounts.
async fn request_otp(
    State(state): State<AppState>,
    Path(name): Path<String>,
    headers: HeaderMap,
    axum::Json(body): axum::Json<EmailBody>,
) -> ApiResult<Response> {
    let c = collection(&state, &name)?;
    let email = body.email.trim().to_string();
    if email.is_empty() {
        return Err(Error::BadRequest("an email is required".into()).into());
    }
    let ip = session::client_ip(&headers);
    if let Err(retry) = state
        .limits
        .check_mail(&email)
        .and_then(|()| state.limits.check(&email, ip.as_deref()))
    {
        return Ok(too_many_requests(
            retry,
            "too many sign-in codes; try again later",
        ));
    }

    let found = {
        let conn = state.db.conn().await?;
        db_auth::find_by_email(&**conn, &c, &email).await?
    };
    if let Some((id, _)) = found {
        let code = session::code();
        // `issue_otp` takes seconds, for its sweep; the row is spent by `CODE_TTL_SECS`.
        db_auth::issue_otp(
            &state.db,
            &c.id,
            &id,
            db_auth::AUTH_OTP,
            &session::hash(&code),
            &email,
            CODE_TTL_SECS,
        )
        .await?;
        if let Err(e) = mail::send(
            &state.db,
            &email,
            "Your sign-in code",
            format!(
                "Your sign-in code is {code}\nIt expires in {} minutes.",
                CODE_TTL_SECS / 60
            ),
        )
        .await
        {
            // The caller learns nothing; the operator must.
            tracing::error!(error = %e, "could not mail a sign-in code");
        }
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// Spend a sign-in code. The code is the proof, so no password is asked for. Attempts
/// are counted per caller address rather than per email: the code alone names the
/// account, so there is no email to key on.
async fn with_otp(
    State(state): State<AppState>,
    Path(name): Path<String>,
    headers: HeaderMap,
    axum::Json(body): axum::Json<OtpSignIn>,
) -> ApiResult<Response> {
    let c = collection(&state, &name)?;
    let ip = session::client_ip(&headers);
    let key = ip.clone().unwrap_or_default();
    if let Err(retry) = state.limits.check(&key, ip.as_deref()) {
        return Ok(too_many_requests(
            retry,
            "too many sign-in attempts; try again later",
        ));
    }

    // Typed off a screen: ignore case, spaces and dashes.
    let code = totp::normalise(&body.code);
    let taken = db_auth::take_code(
        &state.db,
        &c,
        db_auth::AUTH_OTP,
        &session::hash(&code),
        CODE_TTL_SECS,
    )
    .await?;
    let Some(id) = taken else {
        return Err(Error::Unauthorized("invalid or expired sign-in code".into()).into());
    };

    if !body.email.trim().is_empty() {
        state.limits.forgive(body.email.trim());
    }
    after_first_factor(&state, &c, &id, ip.as_deref(), &headers).await
}

/// Seconds since the epoch, for TOTP. A clock set before 1970 is not worth a branch.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The first factor passed (a password or a mailed code): answer a session, or a
/// challenge when the account has a confirmed second factor. Both ways in go through
/// here, so neither can skip the second factor.
async fn after_first_factor(
    state: &AppState,
    c: &Collection,
    id: &str,
    ip: Option<&str>,
    headers: &HeaderMap,
) -> ApiResult<Response> {
    match challenge(state, c, id).await? {
        Some(token) => Ok(ok(json!({ "mfaToken": token, "mfaRequired": true })).into_response()),
        None => sign_in(state, c, id, ip, headers).await,
    }
}

/// A one-shot token that only `auth-with-mfa` can spend, when the account has a
/// confirmed second factor; it names the account, so the challenge body need not.
async fn challenge(state: &AppState, c: &Collection, id: &str) -> ApiResult<Option<String>> {
    let Some(factor) = db_mfa::get(&state.db, &c.id, id).await? else {
        return Ok(None);
    };
    if !factor.confirmed {
        return Ok(None);
    }
    let token = session::token();
    db_auth::issue_otp(
        &state.db,
        &c.id,
        id,
        db_auth::MFA,
        &session::hash(&token),
        "",
        MFA_TTL_SECS,
    )
    .await?;
    Ok(Some(token))
}

#[derive(Deserialize)]
struct MfaSignIn {
    #[serde(rename = "mfaToken")]
    mfa_token: String,
    code: String,
}

#[derive(Deserialize)]
struct CodeBody {
    code: String,
}

#[derive(Deserialize)]
struct PasswordBody {
    password: String,
}

/// Spend the second-factor token and the code (or a recovery code) for a session.
async fn with_mfa(
    State(state): State<AppState>,
    Path(name): Path<String>,
    headers: HeaderMap,
    axum::Json(body): axum::Json<MfaSignIn>,
) -> ApiResult<Response> {
    let c = collection(&state, &name)?;
    let ip = session::client_ip(&headers);
    let key = ip.clone().unwrap_or_default();
    if let Err(retry) = state.limits.check(&key, ip.as_deref()) {
        return Ok(too_many_requests(
            retry,
            "too many sign-in attempts; try again later",
        ));
    }

    let hash = session::hash(body.mfa_token.trim());
    let Some(id) = db_auth::take_code(&state.db, &c, db_auth::MFA, &hash, MFA_TTL_SECS).await?
    else {
        return Err(Error::Unauthorized(
            "sign in again: the second-factor token has expired".into(),
        )
        .into());
    };
    let Some(factor) = db_mfa::get(&state.db, &c.id, &id).await? else {
        return Err(Error::Unauthorized("this account has no second factor".into()).into());
    };
    if !factor.confirmed {
        return Err(Error::Unauthorized("the second factor is not set up yet".into()).into());
    }

    let code = totp::normalise(&body.code);
    let passed = totp::verify(&factor.secret, &code, now())
        || db_mfa::spend_recovery(&state.db, &c.id, &id, &session::hash(&code)).await?;
    if !passed {
        return Err(Error::Unauthorized("invalid second-factor code".into()).into());
    }
    state.limits.forgive(&key);

    sign_in(&state, &c, &id, ip.as_deref(), &headers).await
}

/// Start an enrolment: a fresh secret, not yet confirmed, plus the URI a QR code
/// holds. Repeatable until confirmed, so a lost app is not a lost account.
async fn mfa_enroll(
    State(state): State<AppState>,
    Path(name): Path<String>,
    caller: Caller,
) -> ApiResult<axum::Json<Value>> {
    let c = collection(&state, &name)?;
    let user = own_account(&caller, &c)?;
    if db_mfa::get(&state.db, &c.id, &user.id)
        .await?
        .map(|f| f.confirmed)
        .unwrap_or(false)
    {
        return Err(Error::BadRequest("a second factor is already set up".into()).into());
    }
    let secret = totp::secret();
    db_mfa::enrol(&state.db, &c.id, &user.id, &secret).await?;
    Ok(ok(json!({
        "secret": secret,
        "uri": totp::uri(ISSUER, &user.email, &secret),
    })))
}

/// Prove the app was set up with a code; the answer carries the recovery codes, shown
/// once. This is what arms the second factor.
async fn mfa_confirm(
    State(state): State<AppState>,
    Path(name): Path<String>,
    caller: Caller,
    headers: HeaderMap,
    axum::Json(body): axum::Json<CodeBody>,
) -> ApiResult<Response> {
    let c = collection(&state, &name)?;
    let user = own_account(&caller, &c)?;
    if let Err(retry) = state
        .limits
        .check(&user.id, session::client_ip(&headers).as_deref())
    {
        return Ok(too_many_requests(
            retry,
            "too many wrong codes; try again later",
        ));
    }

    let Some(factor) = db_mfa::get(&state.db, &c.id, &user.id).await? else {
        return Err(Error::BadRequest("start an enrolment first".into()).into());
    };
    if factor.confirmed {
        return Err(Error::BadRequest("a second factor is already set up".into()).into());
    }
    if !totp::verify(&factor.secret, &body.code, now()) {
        return Err(Error::Unauthorized("invalid second-factor code".into()).into());
    }

    let codes = totp::recovery_codes();
    // Hashes of normalised codes, the form a user types back.
    let hashes: Vec<String> = codes
        .iter()
        .map(|code| session::hash(&totp::normalise(code)))
        .collect();
    if !db_mfa::confirm(&state.db, &c.id, &user.id, &hashes).await? {
        return Err(Error::BadRequest("start an enrolment first".into()).into());
    }
    state.limits.forgive(&user.id);
    Ok(ok(json!({ "recoveryCodes": codes })).into_response())
}

/// Turn the second factor off. Needs the password: a stolen session must not be able
/// to shed the factor that would have contained it.
async fn mfa_disable(
    State(state): State<AppState>,
    Path(name): Path<String>,
    caller: Caller,
    axum::Json(body): axum::Json<PasswordBody>,
) -> ApiResult<StatusCode> {
    let c = collection(&state, &name)?;
    let user = own_account(&caller, &c)?;
    let Some(stored) = db_auth::password_hash(&state.db, &c, &user.id).await? else {
        return Err(Error::BadRequest("this account has no password".into()).into());
    };
    if !password::verify(body.password, stored).await {
        return Err(Error::Unauthorized("invalid password".into()).into());
    }
    db_mfa::disable(&state.db, &c.id, &user.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct TokenBody {
    token: String,
}

#[derive(Deserialize)]
struct EmailBody {
    #[serde(default)]
    email: String,
}

#[derive(Deserialize)]
struct ResetBody {
    token: String,
    password: String,
    #[serde(rename = "passwordConfirm", default)]
    password_confirm: String,
}

/// Mail a confirmation token to the signed-in account's address.
async fn request_verification(
    State(state): State<AppState>,
    Path(name): Path<String>,
    caller: Caller,
) -> ApiResult<Response> {
    let c = collection(&state, &name)?;
    let user = own_account(&caller, &c)?;
    if user.record.get("verified").and_then(Value::as_bool) == Some(true) {
        return Err(Error::BadRequest("this email is already verified".into()).into());
    }
    if user.email.is_empty() {
        return Err(Error::BadRequest("this account has no email address".into()).into());
    }

    if let Err(retry) = state.limits.check_mail(&user.email) {
        return Ok(too_many_requests(
            retry,
            "too many verification mails; try again later",
        ));
    }

    let token = session::token();
    db_auth::issue_otp(
        &state.db,
        &c.id,
        &user.id,
        db_auth::VERIFICATION,
        &session::hash(&token),
        &user.email,
        OTP_TTL_HOURS * 3600,
    )
    .await?;
    mail::send(
        &state.db,
        &user.email,
        "Confirm your email address",
        format!("Your confirmation token is {token}\nIt expires in {OTP_TTL_HOURS} hours."),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// Spend a confirmation token. Works without a session: the token is the proof.
async fn confirm_verification(
    State(state): State<AppState>,
    Path(name): Path<String>,
    axum::Json(body): axum::Json<TokenBody>,
) -> ApiResult<StatusCode> {
    let c = collection(&state, &name)?;
    let token = session::hash(body.token.trim());
    let confirmed = db_auth::confirm_verification(&state.db, &c, &token, OTP_TTL_HOURS).await?;
    confirmed.ok_or_else(|| Error::Validation("invalid or expired token".into()))?;
    Ok(StatusCode::NO_CONTENT)
}

/// Mail a reset token. The answer never says whether the address exists: 204 either
/// way, so this cannot be used to enumerate accounts.
async fn request_password_reset(
    State(state): State<AppState>,
    Path(name): Path<String>,
    headers: HeaderMap,
    axum::Json(body): axum::Json<EmailBody>,
) -> ApiResult<Response> {
    let c = collection(&state, &name)?;
    if !c.allow_password_reset() {
        return Err(
            Error::Forbidden("password reset is disabled for this collection".into()).into(),
        );
    }
    let email = body.email.trim().to_string();
    if email.is_empty() {
        return Err(Error::BadRequest("an email is required".into()).into());
    }
    let ip = session::client_ip(&headers);
    if let Err(retry) = state
        .limits
        .check_mail(&email)
        .and_then(|()| state.limits.check_reset(&email, ip.as_deref()))
    {
        return Ok(too_many_requests(
            retry,
            "too many reset requests; try again later",
        ));
    }

    let found = {
        let conn = state.db.conn().await?;
        db_auth::find_by_email(&**conn, &c, &email).await?
    };
    if let Some((id, _)) = found {
        let db = state.db.clone();
        let collection_id = c.id.clone();
        let token = session::token();
        let hash = session::hash(&token);
        // Off the request path: a slow mail server must not slow the answer down, and
        // an unknown address must cost the same as a known one.
        // shortcut: not durable. A restart between the answer and the mail loses that
        // one message; a `_jobs` table with a runner would survive it.
        tokio::spawn(async move {
            let stored = db_auth::issue_otp(
                &db,
                &collection_id,
                &id,
                db_auth::PASSWORD_RESET,
                &hash,
                &email,
                OTP_TTL_HOURS * 3600,
            )
            .await;
            if let Err(e) = stored {
                // The caller learns nothing; the operator must.
                tracing::error!(error = %e, "could not store a password reset token");
                return;
            }
            if let Err(e) = mail::send(
                &db,
                &email,
                "Reset your password",
                format!(
                    "Your password reset token is {token}\nIt expires in {OTP_TTL_HOURS} hours."
                ),
            )
            .await
            {
                tracing::error!(error = %e, "could not mail a password reset");
            }
        });
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// Spend a reset token: set the new password and end every session of the account.
async fn confirm_password_reset(
    State(state): State<AppState>,
    Path(name): Path<String>,
    axum::Json(body): axum::Json<ResetBody>,
) -> ApiResult<StatusCode> {
    let c = collection(&state, &name)?;
    if !c.allow_password_reset() {
        return Err(
            Error::Forbidden("password reset is disabled for this collection".into()).into(),
        );
    }
    if body.password != body.password_confirm {
        return Err(Error::Validation("the passwords do not match".into()).into());
    }
    password::check(&body.password)?;

    let stored = password::hash(body.password).await?;
    let token = session::hash(body.token.trim());
    let reset = db_auth::reset_password(&state.db, &c, &token, &stored, OTP_TTL_HOURS).await?;
    reset.ok_or_else(|| Error::Validation("invalid or expired token".into()))?;
    Ok(StatusCode::NO_CONTENT)
}
