//! Where file bytes live: local disk, or an S3-compatible bucket.

use lazypock_core::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The two supported backends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    #[default]
    Local,
    S3,
}

/// The `storage` settings row, and the shape the studio form edits: one flat set
/// of fields, so a save replaces the configuration whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StorageConfig {
    pub backend: Backend,
    /// The local root; empty means the directory the server was started with.
    pub dir: String,
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub access_key_id: String,
    /// Stored, never sent back to a client.
    pub secret_access_key: String,
    /// Every key sits under this prefix; empty means the bucket root.
    pub prefix: String,
    /// A bucket or CDN URL reads are sent to; empty means a presigned URL.
    pub public_base_url: String,
    /// Path-style requests (`endpoint/bucket/key`), as MinIO and R2 want.
    pub force_path_style: bool,
    /// How long a presigned read stays valid. Zero turns presigning off.
    pub presign_ttl: u64,
}

impl Backend {
    pub fn as_str(self) -> &'static str {
        match self {
            Backend::Local => "local",
            Backend::S3 => "s3",
        }
    }

    /// `""` is local, so an untouched form saves the default.
    pub fn parse(value: &str) -> Result<Self> {
        match value.trim() {
            "" | "local" => Ok(Backend::Local),
            "s3" => Ok(Backend::S3),
            other => Err(Error::Validation(format!(
                "{other:?} is not a storage backend; use local or s3"
            ))),
        }
    }
}

impl Default for StorageConfig {
    fn default() -> Self {
        StorageConfig {
            backend: Backend::Local,
            dir: String::new(),
            endpoint: String::new(),
            region: "us-east-1".to_string(),
            bucket: String::new(),
            access_key_id: String::new(),
            secret_access_key: String::new(),
            prefix: String::new(),
            public_base_url: String::new(),
            force_path_style: true,
            presign_ttl: 900,
        }
    }
}

/// The longest SigV4 accepts for a presigned request.
const MAX_PRESIGN: u64 = 7 * 24 * 60 * 60;

impl StorageConfig {
    /// Read a settings row. A row that does not parse is an error rather than a
    /// silent fall back to local disk, which would make stored files vanish.
    pub fn from_value(value: &Value) -> Result<Self> {
        serde_json::from_value(value.clone())
            .map_err(|e| Error::Config(format!("the `storage` setting is not usable: {e}")))
    }

    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    /// Trim what would otherwise produce a broken key or URL, and refuse what
    /// cannot work at all.
    pub fn normalised(mut self) -> Result<Self> {
        self.endpoint = self.endpoint.trim().trim_end_matches('/').to_string();
        self.region = self.region.trim().to_string();
        self.bucket = self.bucket.trim().to_string();
        self.prefix = self.prefix.trim().trim_matches('/').to_string();
        self.prefix = if self.prefix.is_empty() {
            String::new()
        } else {
            format!("{}/", self.prefix)
        };
        self.public_base_url = self
            .public_base_url
            .trim()
            .trim_end_matches('/')
            .to_string();
        self.dir = self.dir.trim().to_string();
        self.presign_ttl = self.presign_ttl.min(MAX_PRESIGN);

        if self.region.is_empty() {
            self.region = "us-east-1".to_string();
        }

        if self.backend == Backend::S3 {
            if self.endpoint.is_empty() {
                return Err(Error::Validation("give the bucket an endpoint".into()));
            }
            if self.bucket.is_empty() {
                return Err(Error::Validation("give the bucket a name".into()));
            }
            if !self.endpoint.starts_with("http://") && !self.endpoint.starts_with("https://") {
                return Err(Error::Validation(
                    "the endpoint is a URL, e.g. https://s3.example.com".into(),
                ));
            }
        }
        Ok(self)
    }

    /// Whether `public_base_url` is set, i.e. reads can be served without signing.
    pub fn has_public_base(&self) -> bool {
        !self.public_base_url.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_missing_row_is_local() {
        let config = StorageConfig::from_value(&json!({})).unwrap();
        assert_eq!(config.backend, Backend::Local);
        assert_eq!(config.presign_ttl, 900);
    }

    #[test]
    fn the_prefix_keeps_one_trailing_slash() {
        let config = StorageConfig::from_value(&json!({ "prefix": " /uploads// " }))
            .unwrap()
            .normalised()
            .unwrap();
        assert_eq!(config.prefix, "uploads/");
    }

    #[test]
    fn s3_without_a_bucket_is_refused() {
        let config = StorageConfig::from_value(&json!({
            "backend": "s3",
            "endpoint": "https://s3.example.com",
        }))
        .unwrap();
        assert!(config.normalised().is_err());
    }

    #[test]
    fn an_endpoint_must_be_a_url() {
        let config = StorageConfig::from_value(&json!({
            "backend": "s3",
            "endpoint": "s3.example.com",
            "bucket": "lazypock",
        }))
        .unwrap();
        assert!(config.normalised().is_err());
    }

    #[test]
    fn a_presign_ttl_is_capped_at_seven_days() {
        let config = StorageConfig::from_value(&json!({ "presignTtl": 9999999 }))
            .unwrap()
            .normalised()
            .unwrap();
        assert_eq!(config.presign_ttl, MAX_PRESIGN);
    }

    #[test]
    fn a_row_that_is_not_a_config_is_an_error() {
        assert!(StorageConfig::from_value(&json!({ "backend": "ftp" })).is_err());
        assert!(StorageConfig::from_value(&json!("nonsense")).is_err());
    }
}
