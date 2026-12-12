//! Stored files: the bytes behind a `_files` row.
//!
//! The bytes live on local disk or in an S3-compatible bucket, chosen by the
//! `storage` setting. A key is a relative path (`posts/ab12cd34.webp`) either way.
//!
//! Variants (the `/api/files/…/400x400` URLs) are generated on first request,
//! written next to the source and remembered in `_files.variants`, so a second
//! request is a plain read.

mod config;
mod local;
mod s3;

use std::path::PathBuf;
use std::sync::Arc;

use arc_swap::ArcSwap;
use image::{ImageFormat, ImageReader, imageops::FilterType};
use lazypock_core::{Error, Result};

pub use config::{Backend, StorageConfig};
pub use local::Local;
pub use s3::S3;

/// Where the variants live: `<file>_400x400.webp` next to `<file>.webp`.
pub fn variant_key(key: &str, size: &str) -> String {
    match key.rsplit_once('.') {
        Some((stem, _)) => format!("{stem}_{size}.webp"),
        None => format!("{key}_{size}.webp"),
    }
}

/// The active backend.
#[derive(Clone, Debug)]
enum Store {
    Local(Local),
    S3(S3),
}

/// The bytes of a stored file, behind whichever backend the `storage` setting
/// chose. Swapping the setting swaps the backend without a restart.
#[derive(Clone, Debug)]
pub struct Files {
    store: Arc<ArcSwap<Store>>,
}

impl Files {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Files {
            store: Arc::new(ArcSwap::from_pointee(Store::Local(Local::new(root)))),
        }
    }

    /// Point storage at `config`. `default_dir` is where local disk goes when
    /// the setting names no directory.
    pub fn configure(&self, config: &StorageConfig, default_dir: &std::path::Path) -> Result<()> {
        let store = match config.backend {
            Backend::Local => Store::Local(Local::new(dir(config, default_dir))),
            Backend::S3 => Store::S3(S3::new(config)?),
        };
        self.store.store(Arc::new(store));
        Ok(())
    }

    pub async fn save(&self, key: &str, bytes: &[u8]) -> Result<()> {
        match &*self.store.load_full() {
            Store::Local(local) => local.save(key, bytes).await,
            Store::S3(s3) => s3.save(key, bytes).await,
        }
    }

    pub async fn read(&self, key: &str) -> Result<Vec<u8>> {
        match &*self.store.load_full() {
            Store::Local(local) => local.read(key).await,
            Store::S3(s3) => s3.read(key).await,
        }
    }

    pub async fn delete(&self, key: &str) -> Result<()> {
        match &*self.store.load_full() {
            Store::Local(local) => local.delete(key).await,
            Store::S3(s3) => s3.delete(key).await,
        }
    }

    /// Removing twice is not an error: the row is already gone.
    pub async fn remove(&self, key: &str) {
        match &*self.store.load_full() {
            Store::Local(local) => local.remove(key).await,
            Store::S3(s3) => s3.remove(key).await,
        }
    }

    /// A URL that reads `key` without passing through this server, when the
    /// backend can hand one out: the public base URL for a public bucket or
    /// CDN, a presigned URL otherwise. `None` means read it and serve the bytes.
    pub async fn direct_url(&self, key: &str) -> Option<String> {
        let Store::S3(s3) = &*self.store.load_full() else {
            return None;
        };
        if let Some(url) = s3.public_url(key) {
            return Some(url);
        }
        if s3.presign_ttl() == 0 {
            return None;
        }
        s3.presign(key).await.ok()
    }

    /// Writes, reads back and removes a probe object, against `config` even if
    /// it is not saved yet.
    pub async fn probe(config: &StorageConfig, default_dir: &std::path::Path) -> Result<()> {
        match config.backend {
            Backend::Local => probe_local(&Local::new(dir(config, default_dir))).await,
            Backend::S3 => S3::new(config)?.probe().await,
        }
    }
}

/// The directory local disk uses: the configured one, or the server's default.
fn dir<'a>(config: &'a StorageConfig, default_dir: &'a std::path::Path) -> &'a std::path::Path {
    if config.dir.is_empty() {
        default_dir
    } else {
        std::path::Path::new(&config.dir)
    }
}

/// The same check for local disk: write, read back, remove.
async fn probe_local(local: &Local) -> Result<()> {
    let key = format!("_probe/{}", lazypock_core::id::new_id());
    let body = b"lazypock storage probe";
    local
        .save(&key, body)
        .await
        .map_err(|e| Error::Internal(format!("writing a file failed: {e}")))?;
    let back = match local.read(&key).await {
        Ok(bytes) => bytes,
        Err(e) => {
            local.delete(&key).await.ok();
            return Err(Error::Internal(format!(
                "reading the file back failed: {e}"
            )));
        }
    };
    local.delete(&key).await.ok();
    if back != body {
        return Err(Error::Internal(
            "the directory gave back different bytes than were written".into(),
        ));
    }
    Ok(())
}

/// `(width, height)` of an image; `None` for anything the decoder does not know.
pub fn probe(bytes: &[u8]) -> Option<(u32, u32)> {
    ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}

/// Exactly `width`×`height`, cropped around the centre, encoded as WebP.
pub async fn variant(bytes: Vec<u8>, width: u32, height: u32) -> Result<Vec<u8>> {
    tokio::task::spawn_blocking(move || {
        let image = image::load_from_memory(&bytes).map_err(|e| {
            Error::BadRequest(format!(
                "the file is not an image this server can resize: {e}"
            ))
        })?;
        // Filling the box, not fitting inside it: for a wide source a `400x400`
        // and a `400x800` request would otherwise be the same picture.
        let resized = image.resize_to_fill(width, height, FilterType::Lanczos3);
        let mut out = std::io::Cursor::new(Vec::new());
        resized
            .write_to(&mut out, ImageFormat::WebP)
            .map_err(|e| Error::Internal(format!("could not encode a variant: {e}")))?;
        Ok(out.into_inner())
    })
    .await
    .map_err(|e| Error::Internal(format!("the resize did not finish: {e}")))?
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

    #[tokio::test]
    async fn a_variant_is_exactly_the_size_asked_for() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(1600, 900)
            .write_to(&mut png, ImageFormat::Png)
            .unwrap();
        for (w, h) in [(400u32, 400u32), (400, 800)] {
            let out = variant(png.get_ref().clone(), w, h).await.unwrap();
            let thumb = image::load_from_memory(&out).unwrap();
            assert_eq!((thumb.width(), thumb.height()), (w, h));
        }
    }

    #[test]
    fn a_new_files_list_is_local_disk() {
        let files = Files::new("/tmp/files");
        assert!(matches!(&**files.store.load(), Store::Local(_)));
    }

    #[test]
    fn configuring_s3_swaps_the_backend() {
        let files = Files::new("/tmp/files");
        let config = StorageConfig::from_value(&serde_json::json!({
            "backend": "s3",
            "endpoint": "https://s3.example.com",
            "bucket": "lazypock",
        }))
        .unwrap();
        files
            .configure(&config, std::path::Path::new("/tmp/files"))
            .unwrap();
        assert!(matches!(&**files.store.load(), Store::S3(_)));
        // Back to local, with the configured directory.
        files
            .configure(
                &StorageConfig::default(),
                std::path::Path::new("/tmp/files"),
            )
            .unwrap();
        assert!(matches!(&**files.store.load(), Store::Local(_)));
    }

    #[tokio::test]
    async fn local_disk_round_trips_a_probe() {
        let dir =
            std::env::temp_dir().join(format!("lazypock-probe-{}", lazypock_core::id::new_id()));
        Files::probe(&StorageConfig::default(), &dir).await.unwrap();
    }
}
