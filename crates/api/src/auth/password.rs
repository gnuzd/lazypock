//! Password hashing: argon2id, one PHC string per password.
//!
//! The hash is the only thing stored (`password_hash`), never the password, and it
//! never leaves the server: the column is a credential column, so records API
//! responses omit it.
//!
//! Argon2id is deliberately slow (~64 MiB, tens of milliseconds), so every call runs
//! on the blocking pool — a few concurrent sign-ins must not stall the reactor.

use std::sync::LazyLock;

use argon2::{Argon2, PasswordHasher, PasswordVerifier};
use lazypock_core::{Error, Result};
use lazypock_db::Collection;

/// Shortest password accepted. Length is the only strength we can check honestly.
pub const MIN_LEN: usize = 8;
/// Longest password accepted: hashing a megabyte to refuse it is work an attacker
/// gets for free, and no real passphrase needs more.
pub const MAX_LEN: usize = 128;

/// Verified against when the account does not exist, so an unknown email costs the
/// same time as a wrong password and sign-in cannot enumerate accounts.
static DUMMY: LazyLock<String> = LazyLock::new(|| {
    Argon2::default()
        .hash_password(b"lazypock-dummy-password")
        .map(|h| h.to_string())
        .unwrap_or_default()
});

/// Check the shape of a password before spending 64 MiB on it.
pub fn check(password: &str) -> Result<()> {
    let len = password.chars().count();
    if len < MIN_LEN {
        return Err(Error::Validation(format!(
            "password must be at least {MIN_LEN} characters"
        )));
    }
    if len > MAX_LEN {
        return Err(Error::Validation(format!(
            "password must be at most {MAX_LEN} characters"
        )));
    }
    Ok(())
}

/// Hash a password the caller has not confirmed (a reset's second field) yet.
pub async fn hash(password: String) -> Result<String> {
    blocking(move || {
        Argon2::default()
            .hash_password(password.as_bytes())
            .map(|h| h.to_string())
            .map_err(|e| Error::Internal(format!("password hashing failed: {e}")))
    })
    .await?
}

/// `true` when `password` matches `stored`. A hash we cannot parse is a mismatch, not
/// an error: a broken row must not sign anyone in, and must not 500 either.
pub async fn verify(password: String, stored: String) -> bool {
    blocking(move || {
        Argon2::default()
            .verify_password(password.as_bytes(), stored.as_str())
            .is_ok()
    })
    .await
    .unwrap_or(false)
}

/// Spend the same work as a real verification, then fail. Used when no account
/// matched at all, so the response time does not say which.
pub async fn verify_dummy(password: String) {
    let stored = DUMMY.clone();
    let _ = verify(password, stored).await;
}

/// Take a client's `password` (and its confirmation) out of a sign-up or password
/// change body, and return the hash to store. `None` when the body carried no
/// password, which leaves the account's existing one alone.
///
/// The credentials are removed here rather than ignored later: the records API
/// refuses columns a client may not write, and `password` is not one of the columns
/// it knows.
pub async fn prepare(c: &Collection, body: &mut serde_json::Value) -> Result<Option<String>> {
    if !c.ty.is_auth() {
        return Ok(None);
    }
    let Some(map) = body.as_object_mut() else {
        return Ok(None);
    };
    let Some(password) = map.remove("password") else {
        map.remove("passwordConfirm");
        return Ok(None);
    };
    let confirm = map.remove("passwordConfirm");
    let Some(sent) = password.as_str() else {
        return Err(Error::Validation("password must be a string".into()));
    };
    if let Some(confirm) = confirm.as_ref().and_then(|v| v.as_str())
        && confirm != sent
    {
        return Err(Error::Validation("the passwords do not match".into()));
    }
    // An empty password is "leave it": the studio sends `""` for a masked field.
    if sent.is_empty() {
        return Ok(None);
    }
    check(sent)?;
    Ok(Some(hash(sent.to_string()).await?))
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| Error::Internal(format!("password task failed: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_length_ceiling_is_checked_before_hashing() {
        assert!(check(&"a".repeat(MAX_LEN)).is_ok());
        let over = check(&"a".repeat(MAX_LEN + 1)).unwrap_err();
        assert!(over.to_string().contains("at most 128"), "{over}");
        assert!(check("short").is_err());
    }

    #[tokio::test]
    async fn a_hash_verifies_only_its_own_password() {
        let stored = hash("correct horse".into()).await.unwrap();
        assert!(!stored.contains("correct horse"));
        assert!(verify("correct horse".into(), stored.clone()).await);
        assert!(!verify("correct hors".into(), stored.clone()).await);
        // A password reset produces a different hash for the same password (salt).
        assert_ne!(stored, hash("correct horse".into()).await.unwrap());
    }

    #[tokio::test]
    async fn a_corrupt_hash_never_verifies() {
        assert!(!verify("anything".into(), "not a phc string".into()).await);
        assert!(!verify("anything".into(), String::new()).await);
    }

    #[test]
    fn short_and_absurd_passwords_are_refused() {
        assert!(check("short").is_err());
        assert!(check(&"x".repeat(MAX_LEN + 1)).is_err());
        assert!(check("long enough").is_ok());
    }
}
