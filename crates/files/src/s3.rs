//! An S3-compatible bucket: AWS, MinIO, R2, Backblaze, anything that speaks the
//! same API.

use std::sync::Arc;
use std::time::Duration;

use lazypock_core::{Error, Result};
use object_store::ObjectStore;
use object_store::aws::{AmazonS3, AmazonS3Builder};
use object_store::path::Path;
use object_store::signer::Signer;
use reqwest::Method;

use crate::config::StorageConfig;

/// A bucket under a prefix, and how reads are handed out.
#[derive(Clone, Debug)]
pub struct S3 {
    client: Arc<AmazonS3>,
    config: StorageConfig,
}

impl S3 {
    pub fn new(config: &StorageConfig) -> Result<Self> {
        let mut builder = AmazonS3Builder::from_env()
            .with_endpoint(&config.endpoint)
            .with_region(&config.region)
            .with_bucket_name(&config.bucket)
            // `force_path_style` is what MinIO and R2 want; host style is AWS's.
            .with_virtual_hosted_style_request(!config.force_path_style)
            .with_allow_http(config.endpoint.starts_with("http://"));
        if !config.access_key_id.is_empty() {
            builder = builder.with_access_key_id(&config.access_key_id);
        }
        if !config.secret_access_key.is_empty() {
            builder = builder.with_secret_access_key(&config.secret_access_key);
        }
        let client = builder.build().map_err(|e| {
            Error::Validation(format!("the bucket settings do not make a client: {e}"))
        })?;
        Ok(S3 {
            client: Arc::new(client),
            config: config.clone(),
        })
    }

    pub fn presign_ttl(&self) -> u64 {
        self.config.presign_ttl
    }

    /// The object key: the prefix plus the row's key, refusing a key that would
    /// walk out of the prefix.
    fn path(&self, key: &str) -> Result<Path> {
        let invalid = || Error::BadRequest(format!("{key:?} is not a storage key"));
        if key.is_empty() || key.starts_with('/') {
            return Err(invalid());
        }
        for part in key.split('/') {
            if part.is_empty() || part == "." || part == ".." {
                return Err(invalid());
            }
        }
        Ok(Path::from(format!("{}{}", self.config.prefix, key)))
    }

    pub async fn save(&self, key: &str, bytes: &[u8]) -> Result<()> {
        let path = self.path(key)?;
        self.client
            .put(&path, bytes.to_vec().into())
            .await
            .map_err(storage)?;
        Ok(())
    }

    pub async fn read(&self, key: &str) -> Result<Vec<u8>> {
        let path = self.path(key)?;
        let bytes = self
            .client
            .get(&path)
            .await
            .map_err(storage)?
            .bytes()
            .await
            .map_err(storage)?;
        Ok(bytes.to_vec())
    }

    pub async fn delete(&self, key: &str) -> Result<()> {
        let path = self.path(key)?;
        match self.client.delete(&path).await {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
            Err(e) => Err(storage(e)),
        }
    }

    /// Removing twice is not an error: the row is already gone.
    pub async fn remove(&self, key: &str) {
        if let Err(e) = self.delete(key).await {
            tracing::warn!(key, error = %e, "could not remove a stored object");
        }
    }

    /// A URL built from the public base, for a public bucket or a CDN.
    pub fn public_url(&self, key: &str) -> Option<String> {
        if !self.config.has_public_base() {
            return None;
        }
        Some(format!("{}/{}", self.config.public_base_url, encode(key)))
    }

    /// A short-lived URL that reads the key straight from the bucket.
    pub async fn presign(&self, key: &str) -> Result<String> {
        let path = self.path(key)?;
        self.client
            .signed_url(
                Method::GET,
                &path,
                Duration::from_secs(self.config.presign_ttl),
            )
            .await
            .map(|url| url.to_string())
            .map_err(storage)
    }

    /// Writes, reads back and removes a probe object; the error names the step.
    pub async fn probe(&self) -> Result<()> {
        let key = format!("_probe/{}", lazypock_core::id::new_id());
        let body = b"lazypock storage probe";
        self.save(&key, body)
            .await
            .map_err(|e| step("writing an object", e))?;
        match self.read(&key).await {
            Ok(bytes) if bytes == body => {}
            Ok(_) => {
                self.delete(&key).await.ok();
                return Err(Error::Internal(
                    "the bucket gave back different bytes than were written".into(),
                ));
            }
            Err(e) => {
                self.delete(&key).await.ok();
                return Err(step("reading the object back", e));
            }
        }
        self.delete(&key)
            .await
            .map_err(|e| step("deleting the object", e))
    }
}

fn step(what: &str, e: impl std::fmt::Display) -> Error {
    Error::Internal(format!("{what} failed: {e}"))
}

fn storage(e: object_store::Error) -> Error {
    match e {
        object_store::Error::NotFound { .. } => Error::NotFound(format!("storage: {e}")),
        e => Error::Internal(format!("storage: {e}")),
    }
}

/// Percent-encode each path segment, so a name with a space or `#` still makes
/// a URL.
fn encode(key: &str) -> String {
    key.split('/')
        .map(|segment| {
            segment
                .bytes()
                .map(|b| match b {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                        (b as char).to_string()
                    }
                    b => format!("%{b:02X}"),
                })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s3_config() -> StorageConfig {
        StorageConfig::from_value(&serde_json::json!({
            "backend": "s3",
            "endpoint": "https://s3.example.com",
            "bucket": "lazypock",
            "prefix": "uploads/",
        }))
        .unwrap()
    }

    #[test]
    fn keys_are_prefixed_and_cannot_walk_out() {
        let s3 = S3::new(&s3_config()).unwrap();
        assert_eq!(
            s3.path("posts/a.webp").unwrap().as_ref(),
            "uploads/posts/a.webp"
        );
        assert!(s3.path("../a.webp").is_err());
        assert!(s3.path("posts//a.webp").is_err());
        assert!(s3.path("/a.webp").is_err());
    }

    #[test]
    fn a_public_url_escapes_what_a_url_cannot_hold() {
        let mut config = s3_config();
        config.public_base_url = "https://files.example.com".into();
        let s3 = S3::new(&config).unwrap();
        assert_eq!(
            s3.public_url("my posts/a b.webp").unwrap(),
            "https://files.example.com/my%20posts/a%20b.webp"
        );
        assert!(S3::new(&s3_config()).unwrap().public_url("a").is_none());
    }
}
