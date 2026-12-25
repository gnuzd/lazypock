//! Plugin bundle integrity and signature checks.
//!
//! The signed payload is the canonical pair
//! `b"lazypock-plugin-v1\0" || manifest bytes || b"\0" || wasm bytes`.
//! Production hosts must pass `TrustedKeys`; unsigned bundles are accepted only
//! when the caller explicitly sets `allow_unsigned` for local development.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use sha2::{Digest, Sha256};

use lazypock_core::{Error, Result};

use crate::manifest::PluginManifest;

pub const MAX_WASM_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_BUNDLE_BYTES: usize = MAX_WASM_BYTES + 64 * 1024;
const SIGNING_PREFIX: &[u8] = b"lazypock-plugin-v1\0";

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex_encode(&Sha256::digest(bytes))
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

pub fn signing_payload(manifest_bytes: &[u8], wasm_bytes: &[u8]) -> Vec<u8> {
    let mut payload =
        Vec::with_capacity(SIGNING_PREFIX.len() + manifest_bytes.len() + 1 + wasm_bytes.len());
    payload.extend_from_slice(SIGNING_PREFIX);
    payload.extend_from_slice(manifest_bytes);
    payload.push(0);
    payload.extend_from_slice(wasm_bytes);
    payload
}

pub fn sign_bundle(signing_key: &SigningKey, manifest_bytes: &[u8], wasm_bytes: &[u8]) -> Vec<u8> {
    signing_key
        .sign(&signing_payload(manifest_bytes, wasm_bytes))
        .to_bytes()
        .to_vec()
}

#[derive(Clone, Default)]
pub struct TrustedKeys {
    keys: Vec<VerifyingKey>,
}

impl TrustedKeys {
    pub fn new(keys: impl IntoIterator<Item = VerifyingKey>) -> Self {
        Self {
            keys: keys.into_iter().collect(),
        }
    }

    pub fn from_raw(keys: impl IntoIterator<Item = [u8; 32]>) -> Result<Self> {
        let mut out = Vec::new();
        for raw in keys {
            out.push(
                VerifyingKey::from_bytes(&raw)
                    .map_err(|_| Error::Config("invalid plugin signing public key".into()))?,
            );
        }
        Ok(Self { keys: out })
    }

    pub fn verify(&self, manifest_bytes: &[u8], wasm_bytes: &[u8], signature: &[u8]) -> Result<()> {
        if self.keys.is_empty() {
            return Err(Error::Forbidden(
                "no trusted plugin signing keys configured".into(),
            ));
        }
        let sig_bytes: [u8; 64] = signature
            .try_into()
            .map_err(|_| Error::Forbidden("invalid plugin signature length".into()))?;
        let signature = Signature::from_bytes(&sig_bytes);
        let payload = signing_payload(manifest_bytes, wasm_bytes);
        if self
            .keys
            .iter()
            .any(|key| key.verify_strict(&payload, &signature).is_ok())
        {
            Ok(())
        } else {
            Err(Error::Forbidden("plugin signature is not trusted".into()))
        }
    }
}

#[derive(Debug, Clone)]
pub struct PluginBundle {
    pub manifest: PluginManifest,
    pub manifest_bytes: Vec<u8>,
    pub wasm: Vec<u8>,
    pub sha256: String,
    pub signed: bool,
}

impl PluginBundle {
    pub fn from_parts(
        manifest_bytes: &[u8],
        wasm: Vec<u8>,
        signature: Option<&[u8]>,
        trusted: Option<&TrustedKeys>,
        allow_unsigned: bool,
    ) -> Result<Self> {
        if manifest_bytes.len() > crate::manifest::MAX_MANIFEST_BYTES {
            return Err(Error::Validation("plugin manifest is too large".into()));
        }
        if wasm.is_empty() || wasm.len() > MAX_WASM_BYTES {
            return Err(Error::Validation(
                "plugin wasm is empty or too large".into(),
            ));
        }
        let manifest_text = std::str::from_utf8(manifest_bytes)
            .map_err(|_| Error::Validation("plugin manifest must be UTF-8".into()))?;
        let manifest = PluginManifest::parse(manifest_text)?;

        let signed = match signature {
            Some(sig) => {
                let keys = trusted.ok_or_else(|| {
                    Error::Forbidden(
                        "plugin signature present but no trusted keys configured".into(),
                    )
                })?;
                keys.verify(manifest_bytes, &wasm, sig)?;
                true
            }
            None if allow_unsigned => false,
            None => {
                return Err(Error::Forbidden(
                    "plugin bundle is unsigned; signed bundles are required".into(),
                ));
            }
        };

        let mut hasher = Sha256::new();
        hasher.update(&wasm);
        hasher.update(manifest_bytes);
        let sha256 = hex_encode(&hasher.finalize());

        Ok(Self {
            manifest,
            manifest_bytes: manifest_bytes.to_vec(),
            wasm,
            sha256,
            signed,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &[u8] =
        b"id = \"demo\"\nname = \"Demo\"\nversion = \"1.0.0\"\napi = 1\nentry = \"plugin.wasm\"\n";

    #[test]
    fn verifies_signed_bundle_and_rejects_tampering() {
        let key = SigningKey::from_bytes(&[9_u8; 32]);
        let trusted = TrustedKeys::new([key.verifying_key()]);
        let wasm = b"\0asm-fake".to_vec();
        let sig = sign_bundle(&key, MANIFEST, &wasm);
        let bundle =
            PluginBundle::from_parts(MANIFEST, wasm.clone(), Some(&sig), Some(&trusted), false)
                .unwrap();
        assert!(bundle.signed);

        let mut bad_wasm = wasm;
        bad_wasm.push(1);
        assert!(
            PluginBundle::from_parts(MANIFEST, bad_wasm, Some(&sig), Some(&trusted), false)
                .is_err()
        );
        assert!(
            PluginBundle::from_parts(
                MANIFEST,
                b"\0asm-fake".to_vec(),
                Some(&sig),
                Some(&TrustedKeys::default()),
                false
            )
            .is_err()
        );
    }

    #[test]
    fn unsigned_is_rejected_unless_explicitly_allowed() {
        assert!(
            PluginBundle::from_parts(MANIFEST, b"\0asm-fake".to_vec(), None, None, false).is_err()
        );
        let bundle =
            PluginBundle::from_parts(MANIFEST, b"\0asm-fake".to_vec(), None, None, true).unwrap();
        assert!(!bundle.signed);
    }

    #[test]
    fn rejects_oversized_wasm_and_invalid_manifest() {
        assert!(
            PluginBundle::from_parts(MANIFEST, vec![0; MAX_WASM_BYTES + 1], None, None, true)
                .is_err()
        );
        assert!(
            PluginBundle::from_parts(b"not toml", b"\0asm".to_vec(), None, None, true).is_err()
        );
    }
}
