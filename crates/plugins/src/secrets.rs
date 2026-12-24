//! Encrypted plugin secret storage.
//!
//! Ciphertext is bound to the owning plugin id as AAD, so copying a ciphertext
//! row from one plugin to another cannot decrypt it. Logs never print the
//! plaintext or ciphertext.

use base64::Engine as _;
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{ChaCha20Poly1305, KeyInit, Nonce};

use lazypock_core::{Error, Result};

pub const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 12;

#[derive(Clone)]
pub struct SecretCipher {
    key: [u8; KEY_LEN],
}

impl SecretCipher {
    pub fn from_bytes(key: [u8; KEY_LEN]) -> Self {
        Self { key }
    }

    pub fn from_base64(text: &str) -> Result<Self> {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(text.trim())
            .map_err(|_| Error::Config("plugin master key must be base64".into()))?;
        let key: [u8; KEY_LEN] = bytes
            .try_into()
            .map_err(|_| Error::Config("plugin master key must be 32 bytes".into()))?;
        Ok(Self { key })
    }

    pub fn encrypt(&self, plugin_id: &str, plaintext: &str) -> Result<Vec<u8>> {
        let cipher = ChaCha20Poly1305::new((&self.key).into());
        let mut nonce = [0_u8; NONCE_LEN];
        getrandom::fill(&mut nonce).map_err(|_| Error::Internal("os random unavailable".into()))?;
        let ciphertext = cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: plaintext.as_bytes(),
                    aad: plugin_id.as_bytes(),
                },
            )
            .map_err(|_| Error::Internal("plugin secret encryption failed".into()))?;
        let mut out = Vec::with_capacity(NONCE_LEN + ciphertext.len());
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&ciphertext);
        Ok(out)
    }

    pub fn decrypt(&self, plugin_id: &str, blob: &[u8]) -> Result<String> {
        if blob.len() < NONCE_LEN {
            return Err(Error::Forbidden("invalid plugin secret blob".into()));
        }
        let (nonce, ciphertext) = blob.split_at(NONCE_LEN);
        let cipher = ChaCha20Poly1305::new((&self.key).into());
        let plaintext = cipher
            .decrypt(
                Nonce::from_slice(nonce),
                Payload {
                    msg: ciphertext,
                    aad: plugin_id.as_bytes(),
                },
            )
            .map_err(|_| Error::Forbidden("plugin secret could not be decrypted".into()))?;
        String::from_utf8(plaintext)
            .map_err(|_| Error::Forbidden("plugin secret is not UTF-8".into()))
    }
}

/// Keep guest log lines bounded and free of control characters.
pub fn sanitize_log_message(message: &str) -> String {
    let mut clean = String::new();
    let mut truncated = false;
    for c in message.chars().filter(|c| !c.is_control()) {
        if clean.chars().count() >= 1024 {
            truncated = true;
            break;
        }
        clean.push(c);
    }
    if truncated {
        clean.push('…');
    }
    clean
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypts_with_plugin_aad_and_rejects_cross_plugin_or_tamper() {
        let cipher = SecretCipher::from_bytes([3_u8; KEY_LEN]);
        let blob = cipher.encrypt("payments", "sk_live_secret").unwrap();
        assert_eq!(cipher.decrypt("payments", &blob).unwrap(), "sk_live_secret");
        assert!(cipher.decrypt("other-plugin", &blob).is_err());

        let mut tampered = blob.clone();
        tampered[20] ^= 1;
        assert!(cipher.decrypt("payments", &tampered).is_err());
    }

    #[test]
    fn key_parsing_is_strict() {
        let key = base64::engine::general_purpose::STANDARD.encode([7_u8; KEY_LEN]);
        assert!(SecretCipher::from_base64(&key).is_ok());
        assert!(SecretCipher::from_base64("not-base64").is_err());
        assert!(
            SecretCipher::from_base64(
                &base64::engine::general_purpose::STANDARD.encode([7_u8; 16])
            )
            .is_err()
        );
    }

    #[test]
    fn sanitizes_control_characters_and_truncates() {
        assert_eq!(sanitize_log_message("a\nb\tc"), "abc");
        assert!(sanitize_log_message(&"x".repeat(2000)).chars().count() <= 1025);
    }
}
