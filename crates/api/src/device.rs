//! Device-key authentication: Ed25519 enrollment and short-lived sessions.
//!
//! The server never sees a password. A studio device generates an Ed25519
//! keypair and keeps the private key on the device; it enrolls the public key
//! once with a one-time setup token. Every later call is a proof of possession:
//! ask for a nonce, sign `nonce\nurl\ntimestamp` (see [`signed_message`]),
//! exchange nonce + signature for a bearer token that lives 15 minutes.
//!
//! Enrolled devices and the unspent setup token live in a small JSON file, so a
//! restart keeps them. Nonces and session tokens are in memory only: they live
//! seconds to minutes, and a restart dropping them is a safe failure.
//!
//! The file is the trust root — it is written `0600` on Unix and is the only
//! place the setup token exists. It is written atomically (temp file + rename).
//!
//! A timed comparison would leak the setup token byte by byte; [`constant_time_eq`]
//! avoids that for a few lines.

use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::{Mutex, MutexGuard},
    time::{SystemTime, UNIX_EPOCH},
};

use ed25519_dalek::{Signature, VerifyingKey};
use lazypock_core::{Error, Result};
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};

/// How long a nonce stays good for.
pub const NONCE_TTL_SECS: u64 = 300;
/// How long a session token stays good for.
pub const SESSION_TTL_SECS: u64 = 900;
/// How far a signed timestamp may sit from the server's clock.
pub const CLOCK_SKEW_SECS: u64 = 60;
/// The length of a random token (setup, nonce, session) in bytes.
const TOKEN_BYTES: usize = 32;
/// The longest a device name may be.
const MAX_DEVICE_NAME: usize = 100;
/// The longest a signed URL may be.
const MAX_URL: usize = 2048;

/// An enrolled device: its name and the Ed25519 key it signs with.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// Ed25519 public key, lowercase hex (32 bytes).
    pub public_key: String,
    pub created_at: u64,
}

/// What a restart must keep.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    devices: Vec<Device>,
    /// The unspent one-time setup token, in the clear: the file is the trust
    /// root, and keeping it readable is what lets a restart reprint it. It is
    /// cleared the moment it enrolls a device.
    setup_token: Option<String>,
}

struct Nonce {
    device_id: String,
    expires_at: u64,
}

struct Session {
    device_id: String,
    expires_at: u64,
}

#[derive(Default)]
struct Inner {
    saved: Saved,
    nonces: HashMap<String, Nonce>,
    sessions: HashMap<String, Session>,
}

/// The enrolled devices and the tokens that are outstanding. Cheap to clone
/// through an `Arc`; every method locks.
pub struct Auth {
    path: PathBuf,
    inner: Mutex<Inner>,
}

impl std::fmt::Debug for Auth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Auth")
            .field("path", &self.path)
            .field("devices", &self.device_count())
            .finish_non_exhaustive()
    }
}

impl Auth {
    /// Reads the state file, generating a setup token when no device is
    /// enrolled yet. A missing file is a fresh install, not an error.
    pub fn load(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        let saved = match fs::read(&path) {
            Ok(bytes) if !bytes.is_empty() => serde_json::from_slice(&bytes)
                .map_err(|error| Error::Internal(format!("{}: {error}", path.display())))?,
            Ok(_) => Saved::default(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Saved::default(),
            Err(error) => return Err(Error::Internal(format!("{}: {error}", path.display()))),
        };
        let auth = Auth {
            path,
            inner: Mutex::new(Inner {
                saved,
                ..Inner::default()
            }),
        };
        {
            let mut inner = auth.lock();
            if inner.saved.devices.is_empty() && inner.saved.setup_token.is_none() {
                inner.saved.setup_token = Some(random_hex(TOKEN_BYTES));
                auth.persist(&inner)?;
            }
        }
        Ok(auth)
    }

    /// The unspent setup token, if there is one: printed at start-up so an
    /// operator can enroll the first device.
    pub fn setup_token(&self) -> Option<String> {
        self.lock().saved.setup_token.clone()
    }

    pub fn device_count(&self) -> usize {
        self.lock().saved.devices.len()
    }

    /// Enrolls a device, spending the setup token. The token is checked in
    /// constant time and cleared, whatever happens after.
    pub fn enroll(&self, setup_token: &str, public_key: &str, device_name: &str) -> Result<Device> {
        let name = device_name.trim();
        if name.is_empty() || name.len() > MAX_DEVICE_NAME {
            return Err(Error::BadRequest(format!(
                "device_name must be 1..={MAX_DEVICE_NAME} characters"
            )));
        }
        decode_public_key(public_key)?;

        let mut inner = self.lock();
        self.prune(&mut inner);
        let expected = inner
            .saved
            .setup_token
            .as_deref()
            .ok_or_else(|| Error::Unauthorized("no setup token is outstanding".into()))?;
        if !constant_time_eq(expected.as_bytes(), setup_token.as_bytes()) {
            return Err(Error::Unauthorized("the setup token is not valid".into()));
        }
        if inner
            .saved
            .devices
            .iter()
            .any(|device| device.public_key.eq_ignore_ascii_case(public_key))
        {
            return Err(Error::Conflict("this key is already enrolled".into()));
        }

        let device = Device {
            id: random_hex(16),
            name: name.to_owned(),
            public_key: public_key.to_ascii_lowercase(),
            created_at: now_secs(),
        };
        inner.saved.devices.push(device.clone());
        // Spent: a setup token enrolls exactly one device.
        inner.saved.setup_token = None;
        self.persist(&inner)?;
        Ok(device)
    }

    /// Mints another one-time setup token, for a new device (an authenticated
    /// device calls this).
    pub fn mint_setup_token(&self) -> Result<String> {
        let mut inner = self.lock();
        let token = random_hex(TOKEN_BYTES);
        inner.saved.setup_token = Some(token.clone());
        self.persist(&inner)?;
        Ok(token)
    }

    /// Issues a nonce for `device_id` to sign.
    pub fn issue_nonce(&self, device_id: &str) -> Result<(String, u64)> {
        let mut inner = self.lock();
        self.prune(&mut inner);
        if !inner
            .saved
            .devices
            .iter()
            .any(|device| device.id == device_id)
        {
            return Err(Error::Unauthorized("unknown device".into()));
        }
        let nonce = random_hex(TOKEN_BYTES);
        let expires_at = now_secs() + NONCE_TTL_SECS;
        inner.nonces.insert(
            nonce.clone(),
            Nonce {
                device_id: device_id.to_owned(),
                expires_at,
            },
        );
        Ok((nonce, expires_at))
    }

    /// Turns a signed nonce into a session token. The nonce is spent whether or
    /// not the signature checks out, so a captured nonce cannot be retried.
    pub fn issue_session(
        &self,
        device_id: &str,
        nonce: &str,
        url: &str,
        timestamp: u64,
        signature: &str,
    ) -> Result<(String, u64)> {
        if url.is_empty() || url.len() > MAX_URL {
            return Err(Error::BadRequest(format!(
                "url must be 1..={MAX_URL} characters"
            )));
        }
        let now = now_secs();
        let skew = now.abs_diff(timestamp);
        if skew > CLOCK_SKEW_SECS {
            return Err(Error::Unauthorized(format!(
                "the timestamp is {skew}s away from the server clock"
            )));
        }
        let signature = decode_signature(signature)?;

        let mut inner = self.lock();
        self.prune(&mut inner);
        let entry = inner
            .nonces
            .remove(nonce)
            .ok_or_else(|| Error::Unauthorized("the nonce is unknown or expired".into()))?;
        if entry.device_id != device_id {
            return Err(Error::Unauthorized(
                "the nonce was issued to another device".into(),
            ));
        }
        let public_key = inner
            .saved
            .devices
            .iter()
            .find(|device| device.id == device_id)
            .map(|device| device.public_key.clone())
            .ok_or_else(|| Error::Unauthorized("unknown device".into()))?;
        let key = decode_public_key(&public_key)?;
        let message = signed_message(nonce, url, timestamp);
        key.verify_strict(message.as_bytes(), &signature)
            .map_err(|_| Error::Unauthorized("the signature is not valid".into()))?;

        let token = random_hex(TOKEN_BYTES);
        let expires_at = now + SESSION_TTL_SECS;
        inner.sessions.insert(
            token.clone(),
            Session {
                device_id: device_id.to_owned(),
                expires_at,
            },
        );
        Ok((token, expires_at))
    }

    /// The device a session token belongs to, if it is live.
    pub fn verify_session(&self, token: &str) -> Result<String> {
        let mut inner = self.lock();
        self.prune(&mut inner);
        inner
            .sessions
            .get(token)
            .map(|session| session.device_id.clone())
            .ok_or_else(|| Error::Unauthorized("the session token is unknown or expired".into()))
    }

    /// Drops expired nonces and sessions; keeping them costs nothing but a
    /// leak, and every entry point can afford it.
    fn prune(&self, inner: &mut Inner) {
        let now = now_secs();
        inner.nonces.retain(|_, nonce| nonce.expires_at > now);
        inner.sessions.retain(|_, session| session.expires_at > now);
    }

    fn persist(&self, inner: &Inner) -> Result<()> {
        let json = serde_json::to_vec_pretty(&inner.saved)
            .map_err(|error| Error::Internal(format!("auth state: {error}")))?;
        let tmp = self.path.with_extension("json.tmp");
        if let Some(dir) = tmp.parent() {
            if !dir.as_os_str().is_empty() {
                fs::create_dir_all(dir)
                    .map_err(|error| Error::Internal(format!("{}: {error}", dir.display())))?;
            }
        }
        fs::write(&tmp, &json)
            .map_err(|error| Error::Internal(format!("{}: {error}", tmp.display())))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
        }
        fs::rename(&tmp, &self.path)
            .map_err(|error| Error::Internal(format!("{}: {error}", self.path.display())))?;
        Ok(())
    }

    /// A poisoned lock means a panic happened while holding it; the state is
    /// still sound, so take it rather than take the server down.
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }
}

/// The bytes a device signs: the nonce, the URL being called, and the Unix
/// seconds, joined by newlines so the fields cannot run together.
pub fn signed_message(nonce: &str, url: &str, timestamp: u64) -> String {
    format!("{nonce}\n{url}\n{timestamp}")
}

fn decode_public_key(text: &str) -> Result<VerifyingKey> {
    let bytes = hex::decode(text).map_err(|_| Error::BadRequest("public_key is not hex".into()))?;
    let bytes: [u8; 32] = bytes
        .try_into()
        .map_err(|_| Error::BadRequest("public_key must be 32 bytes".into()))?;
    VerifyingKey::from_bytes(&bytes)
        .map_err(|_| Error::BadRequest("public_key is not a valid Ed25519 key".into()))
}

fn decode_signature(text: &str) -> Result<Signature> {
    let bytes = hex::decode(text).map_err(|_| Error::BadRequest("signature is not hex".into()))?;
    let bytes: [u8; 64] = bytes
        .try_into()
        .map_err(|_| Error::BadRequest("signature must be 64 bytes".into()))?;
    Ok(Signature::from_bytes(&bytes))
}

fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    OsRng.fill_bytes(&mut buf);
    hex::encode(buf)
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or(0)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_auth() -> Auth {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("lazypock-auth-{}-{n}.json", std::process::id()));
        let _ = fs::remove_file(&path);
        Auth::load(&path).unwrap()
    }

    fn enroll(auth: &Auth) -> (SigningKey, String) {
        let token = auth.setup_token().expect("a bootstrap token");
        let key = SigningKey::generate(&mut OsRng);
        let public = hex::encode(key.verifying_key().to_bytes());
        let device = auth.enroll(&token, &public, "test device").unwrap();
        (key, device.id)
    }

    fn signature(key: &SigningKey, nonce: &str, url: &str, at: u64) -> String {
        hex::encode(
            key.sign(signed_message(nonce, url, at).as_bytes())
                .to_bytes(),
        )
    }

    #[test]
    fn a_fresh_install_generates_one_bootstrap_token() {
        let auth = temp_auth();
        let token = auth.setup_token().unwrap();
        assert_eq!(token.len(), TOKEN_BYTES * 2);
        // A restart keeps the same token, so it can be reprinted.
        let again = Auth::load(auth.path.clone()).unwrap();
        assert_eq!(again.setup_token().as_deref(), Some(token.as_str()));
        let _ = fs::remove_file(&auth.path);
    }

    #[test]
    fn enrolling_spends_the_setup_token() {
        let auth = temp_auth();
        let (_, device_id) = enroll(&auth);
        assert!(!device_id.is_empty());
        assert_eq!(auth.device_count(), 1);
        assert!(auth.setup_token().is_none());
        // The spent token cannot enroll anyone else.
        let public = hex::encode(SigningKey::generate(&mut OsRng).verifying_key().to_bytes());
        assert!(auth.enroll("deadbeef", &public, "intruder").is_err());
        let _ = fs::remove_file(&auth.path);
    }

    #[test]
    fn a_valid_signature_yields_a_live_session() {
        let auth = temp_auth();
        let (key, device_id) = enroll(&auth);
        let (nonce, _) = auth.issue_nonce(&device_id).unwrap();
        let at = now_secs();
        let url = "https://lazypock.test";
        let sig = signature(&key, &nonce, url, at);
        let (token, _) = auth
            .issue_session(&device_id, &nonce, url, at, &sig)
            .unwrap();
        assert_eq!(auth.verify_session(&token).unwrap(), device_id);
        let _ = fs::remove_file(&auth.path);
    }

    #[test]
    fn a_nonce_is_single_use() {
        let auth = temp_auth();
        let (key, device_id) = enroll(&auth);
        let (nonce, _) = auth.issue_nonce(&device_id).unwrap();
        let at = now_secs();
        let url = "https://lazypock.test";
        let sig = signature(&key, &nonce, url, at);
        assert!(
            auth.issue_session(&device_id, &nonce, url, at, &sig)
                .is_ok()
        );
        assert!(
            auth.issue_session(&device_id, &nonce, url, at, &sig)
                .is_err()
        );
        let _ = fs::remove_file(&auth.path);
    }

    #[test]
    fn a_bad_signature_or_a_stale_timestamp_is_refused() {
        let auth = temp_auth();
        let (key, device_id) = enroll(&auth);

        let (nonce, _) = auth.issue_nonce(&device_id).unwrap();
        let at = now_secs();
        let bad = hex::encode([0u8; 64]);
        assert!(
            auth.issue_session(&device_id, &nonce, "https://x", at, &bad)
                .is_err()
        );

        let (nonce, _) = auth.issue_nonce(&device_id).unwrap();
        let stale = at - CLOCK_SKEW_SECS - 1;
        let sig = signature(&key, &nonce, "https://x", stale);
        assert!(
            auth.issue_session(&device_id, &nonce, "https://x", stale, &sig)
                .is_err()
        );

        // A signature for one URL does not cover another.
        let (nonce, _) = auth.issue_nonce(&device_id).unwrap();
        let sig = signature(&key, &nonce, "https://a", at);
        assert!(
            auth.issue_session(&device_id, &nonce, "https://b", at, &sig)
                .is_err()
        );
        let _ = fs::remove_file(&auth.path);
    }

    #[test]
    fn an_unknown_device_gets_no_nonce() {
        let auth = temp_auth();
        assert!(auth.issue_nonce("nobody").is_err());
        let _ = fs::remove_file(&auth.path);
    }
}
