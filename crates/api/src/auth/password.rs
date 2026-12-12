//! Password hashing: argon2id, one PHC string per password.
//!
//! The hash is the only thing stored (`password_hash`), never the password, and it
//! never leaves the server: the column is a credential column, so records API
//! responses omit it.
//!
//! Argon2id is deliberately slow (~64 MiB, tens of milliseconds), so every call runs
//! on the blocking pool — a few concurrent sign-ins must not stall the reactor.

use std::sync::LazyLock;

use argon2::password_hash::phc::PasswordHash;
use argon2::{Algorithm, Argon2, Params, PasswordHasher, PasswordVerifier, Version};
use lazypock_core::{Error, Result};
use lazypock_db::Collection;

/// Shortest password accepted. Length is the only strength we can check honestly.
pub const MIN_LEN: usize = 8;
/// Longest password accepted: hashing a megabyte to refuse it is work an attacker
/// gets for free, and no real passphrase needs more.
pub const MAX_LEN: usize = 128;

/// Argon2id, pinned rather than left to `Argon2::default()`: these are OWASP's current
/// numbers, and a crate update can then neither weaken them nor silently change what a
/// new hash costs. A stored hash made with anything else is upgraded on its next
/// successful verification.
pub const M_COST: u32 = 64 * 1024;
pub const T_COST: u32 = 3;
pub const P_COST: u32 = 1;

fn params() -> Params {
    Params::new(M_COST, T_COST, P_COST, None).expect("the argon2 parameters are valid")
}

fn argon2() -> Argon2<'static> {
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params())
}

/// True when `stored` was made with anything but `params()`. A hash we cannot parse is
/// not upgraded: verification would have failed on it anyway.
fn outdated(stored: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(stored) else {
        return false;
    };
    if parsed.algorithm != Algorithm::Argon2id.ident() {
        return true;
    }
    // Compare the costs, not the whole struct: a parsed hash also carries the output
    // length, which `params()` leaves to the algorithm's default.
    Params::try_from(&parsed)
        .is_ok_and(|p| p.m_cost() != M_COST || p.t_cost() != T_COST || p.p_cost() != P_COST)
}

/// Verified against when the account does not exist, so an unknown email costs the
/// same time as a wrong password and sign-in cannot enumerate accounts.
static DUMMY: LazyLock<String> = LazyLock::new(|| {
    argon2()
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
        argon2()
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
        argon2()
            .verify_password(password.as_bytes(), stored.as_str())
            .is_ok()
    })
    .await
    .unwrap_or(false)
}

/// `(matched, replacement)`. `matched` as `verify`; `replacement` is a fresh hash when
/// the stored one was made with weaker parameters, so the row upgrades itself on the
/// next sign-in instead of waiting for a password change.
pub async fn verify_upgrading(password: String, stored: String) -> (bool, Option<String>) {
    blocking(move || {
        let argon2 = argon2();
        if argon2
            .verify_password(password.as_bytes(), stored.as_str())
            .is_err()
        {
            return (false, None);
        }
        if !outdated(&stored) {
            return (true, None);
        }
        let replacement = argon2
            .hash_password(password.as_bytes())
            .map(|h| h.to_string())
            .ok();
        (true, replacement)
    })
    .await
    .unwrap_or((false, None))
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
    async fn a_weak_hash_is_upgraded_on_its_next_good_verification() {
        let weak = Argon2::new(
            Algorithm::Argon2id,
            Version::V0x13,
            Params::new(8 * 1024, 1, 1, None).unwrap(),
        )
        .hash_password(b"correct horse")
        .unwrap()
        .to_string();
        assert!(outdated(&weak));

        let (matched, newer) = verify_upgrading("correct horse".into(), weak.clone()).await;
        assert!(matched);
        let newer = newer.expect("a weak hash must be replaced");
        // A wrong password must not produce a replacement.
        let (matched, none) = verify_upgrading("wrong horse".into(), weak).await;
        assert!(!matched);
        assert!(none.is_none());
        // The replacement is at current parameters and needs no second upgrade.
        assert!(!outdated(&newer));
        assert!(verify("correct horse".into(), newer).await);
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
