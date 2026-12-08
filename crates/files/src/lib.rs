//! Stored files: the bytes behind a `_files` row.
//!
//! One implementation, local disk. A key is a relative path (`posts/ab12cd34.webp`)
//! so the same key can later map to an object-store key without touching the db.
//!
//! Variants (the `/api/files/…/400x400` URLs) are generated on first request,
//! written next to the source and remembered in `_files.variants`, so a second
//! request is a plain read.

use std::path::{Component, Path, PathBuf};

use image::{ImageFormat, ImageReader};
use lazypock_core::{Error, Result};

/// Where the variants live: `<dir>/<file>_400x400.webp` next to `<dir>/<file>.webp`.
pub fn variant_key(key: &str, size: &str) -> String {
    match key.rsplit_once('.') {
        Some((stem, _)) => format!("{stem}_{size}.webp"),
        None => format!("{key}_{size}.webp"),
    }
}

/// Local disk storage rooted at one directory.
///
/// shortcut: local disk only; an S3 backend implements the same `save`/`read`/`remove`
/// and is chosen from `_files.storage_backend` when object storage is introduced.
#[derive(Clone, Debug)]
pub struct Files {
    root: PathBuf,
}

impl Files {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Files { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// `<root>/<key>`, refusing a key that would leave the root.
    fn path(&self, key: &str) -> Result<PathBuf> {
        let invalid = || Error::BadRequest(format!("{key:?} is not a storage key"));
        if key.is_empty() {
            return Err(invalid());
        }
        let mut out = self.root.clone();
        for part in Path::new(key).components() {
            match part {
                Component::Normal(part) => out.push(part),
                _ => return Err(invalid()),
            }
        }
        Ok(out)
    }

    pub async fn save(&self, key: &str, bytes: &[u8]) -> Result<()> {
        let path = self.path(key)?;
        if let Some(dir) = path.parent() {
            tokio::fs::create_dir_all(dir).await.map_err(io)?;
        }
        // Write then rename, so a reader never sees half a file.
        let temp = path.with_extension(format!("{}.part", key.rsplit('.').next().unwrap_or("")));
        tokio::fs::write(&temp, bytes).await.map_err(io)?;
        tokio::fs::rename(&temp, &path).await.map_err(io)
    }

    /// Removes a stored object. A missing one is fine: a row can outlive its
    /// bytes after a crash, and the caller is cleaning up either way.
    pub async fn delete(&self, key: &str) -> Result<()> {
        match tokio::fs::remove_file(self.path(key)?).await {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(io(e)),
        }
    }

    pub async fn read(&self, key: &str) -> Result<Vec<u8>> {
        let path = self.path(key)?;
        tokio::fs::read(&path).await.map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Error::NotFound(format!("no file {key:?}")),
            _ => io(e),
        })
    }

    /// Removing twice is not an error: the row is already gone.
    pub async fn remove(&self, key: &str) {
        if let Ok(path) = self.path(key) {
            if let Err(e) = tokio::fs::remove_file(&path).await {
                if e.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!(key, error = %e, "could not remove a stored file");
                }
            }
        }
    }
}

/// `(width, height)` of an image; `None` for anything the decoder does not know.
pub fn probe(bytes: &[u8]) -> Option<(u32, u32)> {
    ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}

/// A copy fitted inside `width`×`height` (never enlarged), encoded as WebP.
pub async fn variant(bytes: Vec<u8>, width: u32, height: u32) -> Result<Vec<u8>> {
    tokio::task::spawn_blocking(move || {
        let image = image::load_from_memory(&bytes).map_err(|e| {
            Error::BadRequest(format!(
                "the file is not an image this server can resize: {e}"
            ))
        })?;
        // `thumbnail` fits inside the box and keeps the aspect ratio, so a small
        // source is served at its own size instead of being blown up.
        let resized = image.thumbnail(width, height);
        let mut out = std::io::Cursor::new(Vec::new());
        resized
            .write_to(&mut out, ImageFormat::WebP)
            .map_err(|e| Error::Internal(format!("could not encode a variant: {e}")))?;
        Ok(out.into_inner())
    })
    .await
    .map_err(|e| Error::Internal(format!("the resize did not finish: {e}")))?
}

fn io(e: std::io::Error) -> Error {
    Error::Internal(format!("storage: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variant_keys_sit_next_to_the_source() {
        assert_eq!(
            variant_key("posts/ab.webp", "400x400"),
            "posts/ab_400x400.webp"
        );
        assert_eq!(variant_key("loose", "thumb"), "loose_thumb.webp");
    }

    #[test]
    fn keys_cannot_leave_the_root() {
        let files = Files::new("/tmp/files");
        assert!(files.path("a/b.webp").is_ok());
        assert!(files.path("../etc/passwd").is_err());
        assert!(files.path("/etc/passwd").is_err());
        assert!(files.path("").is_err());
    }
}
