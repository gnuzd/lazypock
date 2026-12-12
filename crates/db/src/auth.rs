//! End-user auth storage: sessions and single-use email tokens.
//!
//! Everything here runs as the schema owner, because it happens *before* the
//! request has an identity (sign-in looks a record up by email, a confirm looks a
//! token up by hash). `_sessions` and `_otps` are default-deny under RLS, so an
//! anonymous or authenticated request can read neither.
//!
//! Timestamps never leave Postgres as a value: every statement compares or computes
//! them with `now()`, so the API never depends on the clock of the node that happens
//! to serve the request, and no timezone conversion is needed here.

use crate::error::PgExt;
use crate::params::typed;
use crate::pool::Db;
use crate::schema::Collection;
use lazypock_core::Result;

/// A live session, joined to the collection it belongs to.
pub struct SessionRow {
    pub collection_id: String,
    /// Collection *name*, so the caller can look the schema up by route segment.
    pub collection: String,
    pub record_id: String,
    pub family_id: String,
}

/// The token kinds `_otps.purpose` can hold.
pub const VERIFICATION: &str = "verification";
pub const PASSWORD_RESET: &str = "password_reset";
/// A short sign-in code, mailed instead of a long token.
pub const AUTH_OTP: &str = "auth_otp";
/// A password already checked, waiting for the second factor.
pub const MFA: &str = "mfa";

/// Store a new session. `token_hash` is SHA-256 of the opaque token, hex.
/// The arguments are all columns of one row; a builder struct would only rename them.
#[allow(clippy::too_many_arguments)]
pub async fn issue_session(
    db: &Db,
    collection_id: &str,
    record_id: &str,
    token_hash: &str,
    family_id: &str,
    ttl_secs: i64,
    ip: Option<&str>,
    user_agent: Option<&str>,
) -> Result<()> {
    let conn = db.conn().await?;
    let id = lazypock_core::id::new_id();
    conn.query_typed(
        "insert into _sessions \
             (id, collection_id, user_id, token_hash, family_id, expires_at, ip, user_agent) \
         values ($1::text, $2::text, $3::text, $4::text, $5::text, \
                 now() + $6::bigint * interval '1 second', $7::text, $8::text)",
        &[
            typed!(id, TEXT),
            typed!(collection_id, TEXT),
            typed!(record_id, TEXT),
            typed!(token_hash, TEXT),
            typed!(family_id, TEXT),
            typed!(ttl_secs, INT8),
            typed!(ip, TEXT),
            typed!(user_agent, TEXT),
        ],
    )
    .await
    .pg()?;
    Ok(())
}

/// A replayed refresh token is a double refresh (two tabs) inside this window and a
/// theft after it: only a theft is worth killing the family over.
pub const REPLAY_GRACE_SECS: i64 = 10;

/// `$2` is the absolute lifetime of a family in days, `0` for none.
const LIVE: &str = "s.revoked_at is null and s.expires_at > now() \
     and ($2::bigint = 0 or s.family_started + $2::bigint * interval '1 day' > now())";

/// The session behind a token hash, if it is live. `max_days` is the absolute age a
/// family may reach; `0` means the idle timeout is the only limit.
pub async fn session(db: &Db, token_hash: &str, max_days: i64) -> Result<Option<SessionRow>> {
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(
            &format!(
                "select s.collection_id, c.name::text, s.user_id, s.family_id \
                 from _sessions s join _collections c on c.id = s.collection_id \
                 where s.token_hash = $1::text and {LIVE}"
            ),
            &[typed!(token_hash, TEXT), typed!(max_days, INT8)],
        )
        .await
        .pg()?;
    let Some(row) = rows.first() else {
        return Ok(None);
    };
    Ok(Some(SessionRow {
        collection_id: row.get(0),
        collection: row.get(1),
        record_id: row.get(2),
        family_id: row.get(3),
    }))
}

/// Push a live session's deadline out by the full TTL. Every authenticated request
/// is a heartbeat, so an active user never expires and an idle one still does. The
/// write is skipped when it would move the deadline by less than 30 seconds: a burst
/// of requests is one write, not one per request.
/// Extending rather than replacing keeps a lowered `session_ttl_days` from cutting a
/// session short mid-use, and the ceiling keeps a used session from outliving the
/// family it belongs to.
pub async fn touch_session(db: &Db, token_hash: &str, ttl_secs: i64, max_days: i64) -> Result<()> {
    let conn = db.conn().await?;
    conn.query_typed(
        "update _sessions \
             set expires_at = least( \
                     greatest(expires_at, now() + $2::bigint * interval '1 second'), \
                     case when $3::bigint = 0 then 'infinity'::timestamptz \
                          else family_started + $3::bigint * interval '1 day' end), \
                 updated = now() \
         where token_hash = $1::text and revoked_at is null and expires_at > now() \
           and least( \
                   greatest(expires_at, now() + $2::bigint * interval '1 second'), \
                   case when $3::bigint = 0 then 'infinity'::timestamptz \
                        else family_started + $3::bigint * interval '1 day' end) \
               > expires_at + interval '30 seconds'",
        &[
            typed!(token_hash, TEXT),
            typed!(ttl_secs, INT8),
            typed!(max_days, INT8),
        ],
    )
    .await
    .pg()?;
    Ok(())
}

/// Delete sessions nobody can use any more and tokens whose flow cannot spend them.
///
/// A revoked or expired session is kept a few days before it goes: a replay noticed
/// late still names the family it belongs to, and the row is not worth a write per
/// check. Returns how many rows went, sessions and tokens together.
pub async fn purge_expired(db: &Db) -> Result<u64> {
    let conn = db.conn().await?;
    let sessions = conn
        .execute(
            "delete from _sessions \
             where coalesce(revoked_at, expires_at) < now() - interval '3 days'",
            &[],
        )
        .await
        .pg()?;
    // Long past any TTL these flows use (24 hours).
    let tokens = conn
        .execute(
            "delete from _otps where created < now() - interval '3 days'",
            &[],
        )
        .await
        .pg()?;
    Ok(sessions + tokens)
}

/// Replace a live session with a fresh token in the same family: the old hash stops
/// working the moment the new one exists, so a stolen copy is worth one request.
pub async fn rotate_session(
    db: &Db,
    old_hash: &str,
    new_hash: &str,
    ttl_secs: i64,
    max_days: i64,
) -> Result<Option<SessionRow>> {
    let mut conn = db.conn().await?;
    let client: &mut tokio_postgres::Client = &mut conn;
    let tx = client.transaction().await.pg()?;

    let rows = tx
        .query_typed(
            &format!(
                "select s.collection_id, c.name::text, s.user_id, s.family_id, s.ip, s.user_agent \
                 from _sessions s join _collections c on c.id = s.collection_id \
                 where s.token_hash = $1::text and {LIVE}"
            ),
            &[typed!(old_hash, TEXT), typed!(max_days, INT8)],
        )
        .await
        .pg()?;
    let Some(row) = rows.first() else {
        return Ok(None);
    };
    let found = SessionRow {
        collection_id: row.get(0),
        collection: row.get(1),
        record_id: row.get(2),
        family_id: row.get(3),
    };
    let ip: Option<String> = row.get(4);
    let user_agent: Option<String> = row.get(5);

    // `rotated_at` as well as `revoked_at`: the pair is what tells a replay from a
    // sign-out, and only the replay revokes the family.
    tx.query_typed(
        "update _sessions \
             set revoked_at = now(), rotated_at = now(), updated = now() \
         where token_hash = $1::text",
        &[typed!(old_hash, TEXT)],
    )
    .await
    .pg()?;
    let id = lazypock_core::id::new_id();
    // `family_started` and the ceiling come from the row just rotated, so the new
    // token cannot outlive the family's absolute end either.
    tx.query_typed(
        "insert into _sessions \
             (id, collection_id, user_id, token_hash, family_id, family_started, \
              expires_at, ip, user_agent) \
         select $1::text, $2::text, $3::text, $4::text, $5::text, s.family_started, \
                least(now() + $6::bigint * interval '1 second', \
                      case when $7::bigint = 0 then 'infinity'::timestamptz \
                           else s.family_started + $7::bigint * interval '1 day' end), \
                $8::text, $9::text \
         from _sessions s where s.token_hash = $10::text",
        &[
            typed!(id, TEXT),
            typed!(found.collection_id, TEXT),
            typed!(found.record_id, TEXT),
            typed!(new_hash, TEXT),
            typed!(found.family_id, TEXT),
            typed!(ttl_secs, INT8),
            typed!(max_days, INT8),
            typed!(ip, TEXT),
            typed!(user_agent, TEXT),
            typed!(old_hash, TEXT),
        ],
    )
    .await
    .pg()?;
    tx.commit().await.pg()?;
    Ok(Some(found))
}

/// Revoke one session. `true` when it was live.
pub async fn revoke_session(db: &Db, token_hash: &str) -> Result<bool> {
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(
            "update _sessions set revoked_at = now(), updated = now() \
             where token_hash = $1::text and revoked_at is null returning id",
            &[typed!(token_hash, TEXT)],
        )
        .await
        .pg()?;
    Ok(!rows.is_empty())
}

/// A token that was rotated out of its family, with who presented it: the caller
/// revokes the family when this is a replay rather than a second tab refreshing.
pub struct Replayed {
    pub family_id: String,
    pub ip: Option<String>,
    pub user_agent: Option<String>,
}

/// The row behind a rotated (not merely expired) token, if the rotation is older
/// than `grace_secs`. Inside the window two tabs refreshing at once stay harmless.
pub async fn replayed(db: &Db, token_hash: &str, grace_secs: i64) -> Result<Option<Replayed>> {
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(
            "select family_id, ip, user_agent from _sessions \
             where token_hash = $1::text and rotated_at is not null \
               and rotated_at <= now() - $2::bigint * interval '1 second'",
            &[typed!(token_hash, TEXT), typed!(grace_secs, INT8)],
        )
        .await
        .pg()?;
    Ok(rows.first().map(|row| Replayed {
        family_id: row.get(0),
        ip: row.get(1),
        user_agent: row.get(2),
    }))
}

/// Revoke every live session of a family. A stolen refresh token means the whole
/// family is suspect: the thief's copy and the honest one both go.
pub async fn revoke_family<C: tokio_postgres::GenericClient>(
    client: &C,
    family_id: &str,
) -> Result<()> {
    client
        .query_typed(
            "update _sessions set revoked_at = now(), updated = now() \
             where family_id = $1::text and revoked_at is null",
            &[typed!(family_id, TEXT)],
        )
        .await
        .pg()?;
    Ok(())
}

/// Revoke every session of one record (password change, reset, account removal).
pub async fn revoke_record_sessions<C: tokio_postgres::GenericClient>(
    client: &C,
    collection_id: &str,
    record_id: &str,
) -> Result<()> {
    revoke_record_sessions_except(client, collection_id, record_id, "").await
}

/// The same, sparing one token: the session that just changed the password keeps
/// working, every other one has to sign in again.
pub async fn revoke_record_sessions_except<C: tokio_postgres::GenericClient>(
    client: &C,
    collection_id: &str,
    record_id: &str,
    keep_hash: &str,
) -> Result<()> {
    client
        .query_typed(
            "update _sessions set revoked_at = now(), updated = now() \
             where collection_id = $1::text and user_id = $2::text and revoked_at is null \
               and ($3::text = '' or token_hash <> $3::text)",
            &[
                typed!(collection_id, TEXT),
                typed!(record_id, TEXT),
                typed!(keep_hash, TEXT),
            ],
        )
        .await
        .pg()?;
    Ok(())
}

/// Mint a single-use email token for `purpose`, replacing any outstanding one for the
/// same record and flow: asking again must not leave two live links.
pub async fn issue_otp(
    db: &Db,
    collection_id: &str,
    record_id: &str,
    purpose: &str,
    token_hash: &str,
    sent_to: &str,
    ttl_secs: i64,
) -> Result<()> {
    let mut conn = db.conn().await?;
    let client: &mut tokio_postgres::Client = &mut conn;
    let tx = client.transaction().await.pg()?;
    tx.query_typed(
        "delete from _otps \
         where collection_ref = $1::text and record_ref = $2::text and purpose = $3::text",
        &[
            typed!(collection_id, TEXT),
            typed!(record_id, TEXT),
            typed!(purpose, TEXT),
        ],
    )
    .await
    .pg()?;
    let id = lazypock_core::id::new_id();
    // Expiry rides on `created`, which `_otps` already has: no column for it.
    tx.query_typed(
        "insert into _otps (id, collection_ref, record_ref, purpose, password_hash, sent_to) \
         values ($1::text, $2::text, $3::text, $4::text, $5::text, $6::text)",
        &[
            typed!(id, TEXT),
            typed!(collection_id, TEXT),
            typed!(record_id, TEXT),
            typed!(purpose, TEXT),
            typed!(token_hash, TEXT),
            typed!(sent_to, TEXT),
        ],
    )
    .await
    .pg()?;
    // Anything older than the TTL is dead weight; a mint is rare enough to sweep.
    tx.query_typed(
        "delete from _otps where created < now() - $1::bigint * interval '1 second'",
        &[typed!(ttl_secs, INT8)],
    )
    .await
    .pg()?;
    tx.commit().await.pg()?;
    Ok(())
}

/// Spend a verification token and mark its record verified. `None` when the token is
/// unknown, expired, or minted for another flow — the caller cannot tell which.
pub async fn confirm_verification(
    db: &Db,
    c: &Collection,
    token_hash: &str,
    ttl_hours: i64,
) -> Result<Option<String>> {
    let mut conn = db.conn().await?;
    let client: &mut tokio_postgres::Client = &mut conn;
    let tx = client.transaction().await.pg()?;
    let Some(record_id) = take(&tx, c, VERIFICATION, token_hash, ttl_hours * 3600).await? else {
        return Ok(None);
    };
    let sql = format!(
        "update {} set \"verified\" = true, \"updated\" = now() where \"id\" = $1::text",
        c.name.quoted()
    );
    tx.query_typed(&sql, &[typed!(record_id, TEXT)])
        .await
        .pg()?;
    tx.commit().await.pg()?;
    Ok(Some(record_id))
}

/// Spend a reset token, store the new password hash, and sign the record out
/// everywhere. `None` when the token is unknown, expired, or another flow's.
pub async fn reset_password(
    db: &Db,
    c: &Collection,
    token_hash: &str,
    password_hash: &str,
    ttl_hours: i64,
) -> Result<Option<String>> {
    let mut conn = db.conn().await?;
    let client: &mut tokio_postgres::Client = &mut conn;
    let tx = client.transaction().await.pg()?;
    let Some(record_id) = take(&tx, c, PASSWORD_RESET, token_hash, ttl_hours * 3600).await? else {
        return Ok(None);
    };
    let sql = format!(
        "update {} set \"password_hash\" = $2::text, \"updated\" = now() where \"id\" = $1::text",
        c.name.quoted()
    );
    tx.query_typed(
        &sql,
        &[typed!(record_id, TEXT), typed!(password_hash, TEXT)],
    )
    .await
    .pg()?;
    // A password change ends every existing session, including the attacker's.
    tx.query_typed(
        "update _sessions set revoked_at = now(), updated = now() \
         where collection_id = $1::text and user_id = $2::text and revoked_at is null",
        &[typed!(c.id, TEXT), typed!(record_id, TEXT)],
    )
    .await
    .pg()?;
    tx.commit().await.pg()?;
    Ok(Some(record_id))
}

/// Replace a stored hash in place. For an upgrade after a successful sign-in — not a
/// password change, so no session is ended.
pub async fn store_password_hash(
    db: &Db,
    c: &Collection,
    record_id: &str,
    password_hash: &str,
) -> Result<()> {
    let conn = db.conn().await?;
    let sql = format!(
        "update {} set \"password_hash\" = $2::text, \"updated\" = now() where \"id\" = $1::text",
        c.name.quoted()
    );
    conn.query_typed(
        &sql,
        &[typed!(record_id, TEXT), typed!(password_hash, TEXT)],
    )
    .await
    .pg()?;
    Ok(())
}

/// Spend a single-use token of any flow, deleting it: one use per token. `None` when
/// it is unknown, expired, or another flow's.
pub async fn take_code(
    db: &Db,
    c: &Collection,
    purpose: &str,
    code_hash: &str,
    ttl_secs: i64,
) -> Result<Option<String>> {
    let mut conn = db.conn().await?;
    let client: &mut tokio_postgres::Client = &mut conn;
    take(client, c, purpose, code_hash, ttl_secs).await
}

/// The stored password hash of one record, for an action that must re-check the
/// password it was not given as a body (turning the second factor off). `None` for a
/// record without a password.
pub async fn password_hash(db: &Db, c: &Collection, record_id: &str) -> Result<Option<String>> {
    let conn = db.conn().await?;
    let sql = format!(
        "select coalesce(\"password_hash\"::text, '') from {} where \"id\" = $1::text",
        c.name.quoted()
    );
    let rows = conn
        .query_typed(&sql, &[typed!(record_id, TEXT)])
        .await
        .pg()?;
    Ok(rows
        .first()
        .map(|r| r.get::<_, String>(0))
        .filter(|h| !h.is_empty()))
}

/// `_otps` rows have no `expires_at`; a token's age is `now() - created`.
async fn take<C: tokio_postgres::GenericClient>(
    client: &C,
    c: &Collection,
    purpose: &str,
    token_hash: &str,
    ttl_secs: i64,
) -> Result<Option<String>> {
    let rows = client
        .query_typed(
            "delete from _otps \
             where collection_ref = $1::text and purpose = $2::text and password_hash = $3::text \
               and created > now() - $4::bigint * interval '1 second' \
             returning record_ref::text",
            &[
                typed!(c.id, TEXT),
                typed!(purpose, TEXT),
                typed!(token_hash, TEXT),
                typed!(ttl_secs, INT8),
            ],
        )
        .await
        .pg()?;
    Ok(rows.first().map(|r| r.get(0)))
}

/// Look an auth record up by email as the owner, for sign-in. Case-insensitive: the
/// unique index is on `lower(email)`.
pub async fn find_by_email(
    client: &(impl tokio_postgres::GenericClient + Sync),
    c: &Collection,
    email: &str,
) -> Result<Option<(String, String)>> {
    let sql = format!(
        "select \"id\"::text, coalesce(\"password_hash\"::text, '') \
         from {} where lower(\"email\") = lower($1::text) limit 1",
        c.name.quoted()
    );
    let rows = client
        .query_typed(&sql, &[typed!(email, TEXT)])
        .await
        .pg()?;
    Ok(rows.first().map(|r| (r.get(0), r.get(1))))
}
