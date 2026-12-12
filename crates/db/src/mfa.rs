//! The second factor: one TOTP secret and its recovery codes per auth record.
//!
//! Called before a session exists (the code is the second proof of sign-in) and from
//! the enrolment endpoints, so everything runs as the schema owner. `_mfa` is
//! default-deny under RLS: no request role can read a secret.

use crate::error::PgExt;
use crate::params::typed;
use crate::pool::Db;
use lazypock_core::Result;

/// One record's second factor.
pub struct Factor {
    pub secret: String,
    pub confirmed: bool,
}

pub async fn get(db: &Db, collection_id: &str, record_id: &str) -> Result<Option<Factor>> {
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(
            "select secret, confirmed from _mfa \
             where collection_ref = $1::text and record_ref = $2::text",
            &[typed!(collection_id, TEXT), typed!(record_id, TEXT)],
        )
        .await
        .pg()?;
    Ok(rows.first().map(|r| Factor {
        secret: r.get(0),
        confirmed: r.get(1),
    }))
}

/// Store a fresh secret, unconfirmed and without recovery codes: enrolling again
/// starts over, so a locked-out user can repeat it.
pub async fn enrol(db: &Db, collection_id: &str, record_id: &str, secret: &str) -> Result<()> {
    let conn = db.conn().await?;
    let id = lazypock_core::id::new_id();
    conn.query_typed(
        "insert into _mfa (id, collection_ref, record_ref, secret) \
         values ($1::text, $2::text, $3::text, $4::text) \
         on conflict (collection_ref, record_ref) do update \
             set secret = excluded.secret, confirmed = false, recovery = '{}', updated = now()",
        &[
            typed!(id, TEXT),
            typed!(collection_id, TEXT),
            typed!(record_id, TEXT),
            typed!(secret, TEXT),
        ],
    )
    .await
    .pg()?;
    Ok(())
}

/// The code was proved with the app: turn the factor on and keep the recovery code
/// hashes. `false` when there was no enrolment in progress.
pub async fn confirm(
    db: &Db,
    collection_id: &str,
    record_id: &str,
    recovery: &[String],
) -> Result<bool> {
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(
            "update _mfa set confirmed = true, recovery = $3::text[], updated = now() \
             where collection_ref = $1::text and record_ref = $2::text and not confirmed \
             returning id::text",
            &[
                typed!(collection_id, TEXT),
                typed!(record_id, TEXT),
                typed!(recovery, TEXT_ARRAY),
            ],
        )
        .await
        .pg()?;
    Ok(!rows.is_empty())
}

/// Forget the factor: the account signs in with its first factor again.
pub async fn disable(db: &Db, collection_id: &str, record_id: &str) -> Result<()> {
    let conn = db.conn().await?;
    conn.query_typed(
        "delete from _mfa where collection_ref = $1::text and record_ref = $2::text",
        &[typed!(collection_id, TEXT), typed!(record_id, TEXT)],
    )
    .await
    .pg()?;
    Ok(())
}

/// Spend one recovery code. `false` when the hash was not outstanding, which is the
/// same answer a wrong code gets.
pub async fn spend_recovery(
    db: &Db,
    collection_id: &str,
    record_id: &str,
    hash: &str,
) -> Result<bool> {
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(
            "update _mfa set recovery = array_remove(recovery, $3::text), updated = now() \
             where collection_ref = $1::text and record_ref = $2::text \
               and $3::text = any(recovery) \
             returning id::text",
            &[
                typed!(collection_id, TEXT),
                typed!(record_id, TEXT),
                typed!(hash, TEXT),
            ],
        )
        .await
        .pg()?;
    Ok(!rows.is_empty())
}
