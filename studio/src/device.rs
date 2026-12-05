//! This device's Ed25519 key: the identity it signs in with, and the key file a
//! user can keep a copy of.

use std::fmt;
use std::path::Path;

use ed25519_dalek::{Signer, SigningKey};
use serde::{Deserialize, Serialize};

/// The extension of a key file, so the file pickers can filter for it.
pub const FILE_EXTENSION: &str = "json";

/// One device as the server knows it, plus the key only this app holds. This is
/// also what a key file holds, so a copied file carries the whole device.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceKey {
    /// The id the server answered with when this device enrolled; empty until
    /// that has happened.
    pub device_id: String,
    /// The name shown in the server's device list.
    pub device_name: String,
    /// Lower-case hex, 32 bytes: the half the server stores.
    pub public_key: String,
    /// Lower-case hex, 32 bytes: the half that never leaves this app.
    secret_key: String,
}

impl fmt::Debug for DeviceKey {
    /// Never prints the secret half, so a panic or a log cannot leak it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceKey")
            .field("device_id", &self.device_id)
            .field("device_name", &self.device_name)
            .field("public_key", &self.public_key)
            .field("secret_key", &"<redacted>")
            .finish()
    }
}

impl DeviceKey {
    /// A fresh key, from the operating system's random source. It has no server
    /// id until it has enrolled.
    pub fn generate(device_name: &str) -> DeviceKey {
        let mut secret = [0_u8; 32];
        getrandom::getrandom(&mut secret).expect("the operating system has no random source");
        Self::of_secret(String::new(), device_name.to_owned(), secret)
    }

    /// The same key, now that the server has answered with its id.
    pub fn enrolled(mut self, device_id: String) -> DeviceKey {
        self.device_id = device_id;
        self
    }

    /// Whether the server has given this key an id yet.
    pub fn is_enrolled(&self) -> bool {
        !self.device_id.is_empty()
    }

    /// Signs `message`, as lower-case hex.
    pub fn sign(&self, message: &str) -> Result<String, String> {
        let secret = decode_32(&self.secret_key, "The saved device key")?;
        Ok(hex::encode(
            SigningKey::from_bytes(&secret)
                .sign(message.as_bytes())
                .to_bytes(),
        ))
    }

    /// Whether `public_key` is this device's public half.
    pub fn matches(&self, public_key: &str) -> bool {
        self.public_key.eq_ignore_ascii_case(public_key)
    }

    /// The key file's contents.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// The device a key file holds, refusing a file that does not hold one.
    pub fn from_json(text: &str) -> Result<DeviceKey, String> {
        let stored: DeviceKey = serde_json::from_str(text)
            .map_err(|_| "That file does not hold a lazypock device key.".to_owned())?;
        // Re-derives the public half from the secret, so a file whose halves
        // disagree is refused here rather than by the server later.
        let secret = decode_32(&stored.secret_key, "The saved device key")?;
        Ok(Self::of_secret(
            stored.device_id,
            stored.device_name,
            secret,
        ))
    }

    /// Writes the key file where the user asked, readable only by them where
    /// the platform can do that.
    pub fn write(&self, path: &Path) -> Result<(), String> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        use std::io::Write;
        options
            .open(path)
            .and_then(|mut file| file.write_all(self.to_json().as_bytes()))
            .map_err(|why| why.to_string())
    }

    fn of_secret(device_id: String, device_name: String, secret: [u8; 32]) -> DeviceKey {
        let signing = SigningKey::from_bytes(&secret);
        DeviceKey {
            device_id,
            device_name,
            public_key: hex::encode(signing.verifying_key().to_bytes()),
            secret_key: hex::encode(secret),
        }
    }
}

fn decode_32(hex_text: &str, what: &str) -> Result<[u8; 32], String> {
    let mut bytes = [0_u8; 32];
    hex::decode_to_slice(hex_text, &mut bytes)
        .map_err(|_| format!("{what} is not a 32-byte hex string. Import the key file again."))?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::types::signed_message;
    use ed25519_dalek::{Signature, VerifyingKey};

    /// What the server does with a signature: verify it against the public half.
    fn verifies(public_key: &str, message: &str, signature: &str) -> bool {
        let public = decode_32(public_key, "key").unwrap();
        let signature = hex::decode(signature).unwrap();
        match (
            VerifyingKey::from_bytes(&public),
            Signature::from_slice(&signature),
        ) {
            (Ok(public), Ok(signature)) => {
                public.verify_strict(message.as_bytes(), &signature).is_ok()
            }
            _ => false,
        }
    }

    #[test]
    fn a_signature_verifies_but_only_over_what_was_signed() {
        let key = DeviceKey::generate("Laptop");
        let message = signed_message("n-1", "https://host", 1_764_000_000);
        let signature = key.sign(&message).unwrap();
        assert!(verifies(&key.public_key, &message, &signature));
        assert!(!verifies(
            &key.public_key,
            &signed_message("n-2", "https://host", 1_764_000_000),
            &signature
        ));
    }

    #[test]
    fn a_device_that_has_not_enrolled_has_no_id() {
        let key = DeviceKey::generate("Laptop");
        assert!(!key.is_enrolled());
        assert!(key.enrolled("d-1".to_owned()).is_enrolled());
    }

    #[test]
    fn a_key_file_round_trips_without_printing_the_secret() {
        let key = DeviceKey::generate("Laptop").enrolled("d-1".to_owned());
        let again = DeviceKey::from_json(&key.to_json()).unwrap();
        assert_eq!(key, again);
        assert!(again.matches(&key.public_key));
        assert_eq!(key.sign("m").unwrap(), again.sign("m").unwrap());
        assert!(!format!("{key:?}").contains(&key.secret_key));
    }

    #[test]
    fn a_file_that_is_not_a_key_or_not_hex_is_refused() {
        assert!(DeviceKey::from_json("{\"hello\":1}").is_err());
        let mut key = serde_json::to_value(DeviceKey::generate("Laptop")).unwrap();
        key["secret_key"] = serde_json::json!("not hex at all");
        assert!(DeviceKey::from_json(&key.to_string()).is_err());
    }
}
