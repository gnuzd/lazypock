//! This device's Ed25519 key: the identity it signs in with. Only the public
//! half ever reaches the server.

use std::fmt;

use ed25519_dalek::{Signer, SigningKey};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceKey {
    /// The id the server answered with when this device enrolled; empty until then.
    pub device_id: String,
    pub device_name: String,
    /// Lower-case hex, 32 bytes.
    pub public_key: String,
    /// Lower-case hex, 32 bytes. Never leaves this app.
    secret_key: String,
}

impl fmt::Debug for DeviceKey {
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
    pub fn generate(device_name: &str) -> DeviceKey {
        let mut secret = [0_u8; 32];
        getrandom::fill(&mut secret).expect("the operating system has no random source");
        Self::of_secret(String::new(), device_name.to_owned(), secret)
    }

    pub fn is_enrolled(&self) -> bool {
        !self.device_id.is_empty()
    }

    /// Signs `message`, as lower-case hex.
    pub fn sign(&self, message: &str) -> Result<String, String> {
        let secret = decode_32(&self.secret_key)?;
        Ok(hex::encode(
            SigningKey::from_bytes(&secret)
                .sign(message.as_bytes())
                .to_bytes(),
        ))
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

fn decode_32(hex_text: &str) -> Result<[u8; 32], String> {
    let mut bytes = [0_u8; 32];
    hex::decode_to_slice(hex_text, &mut bytes)
        .map_err(|_| "The saved device key is damaged. Enroll this device again.".to_owned())?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signature, VerifyingKey};

    fn verifies(public_key: &str, message: &str, signature: &str) -> bool {
        let public = decode_32(public_key).unwrap();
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
        let signature = key.sign("nonce\nurl\ntime").unwrap();
        assert!(verifies(&key.public_key, "nonce\nurl\ntime", &signature));
        assert!(!verifies(&key.public_key, "other\nurl\ntime", &signature));
    }
}
