//! The `storage` setting: where file bytes live, and how the studio edits it.

use lazypock_core::Result;
use lazypock_db::{Db, settings};
use lazypock_files::Files;
pub use lazypock_files::{Backend, StorageConfig};

/// Reads the setting and points storage at it. No row means local disk under
/// `default_dir`, which is also what the server starts with.
pub async fn load(db: &Db, files: &Files, default_dir: &std::path::Path) -> Result<()> {
    let config = match settings::get(db, settings::STORAGE).await? {
        Some(value) => StorageConfig::from_value(&value)?,
        None => StorageConfig::default(),
    };
    files.configure(&config, default_dir)
}

/// The stored configuration, secret included.
pub async fn read(db: &Db) -> Result<StorageConfig> {
    match settings::get(db, settings::STORAGE).await? {
        Some(value) => StorageConfig::from_value(&value),
        None => Ok(StorageConfig::default()),
    }
}

/// Check a configuration the way saving or testing will use it. An empty secret
/// keeps the stored one, because the form is never sent the secret back.
async fn resolve(db: &Db, mut config: StorageConfig) -> Result<StorageConfig> {
    config = config.normalised()?;
    if config.secret_access_key.is_empty() {
        config.secret_access_key = read(db).await?.secret_access_key;
    }
    Ok(config)
}

/// Stores a new configuration and applies it at once.
pub async fn write(
    db: &Db,
    files: &Files,
    default_dir: &std::path::Path,
    config: StorageConfig,
) -> Result<StorageConfig> {
    let config = resolve(db, config).await?;
    // Build the client before saving: a configuration that cannot work must not
    // be stored, or the next start would fail on it.
    files.configure(&config, default_dir)?;
    settings::put(db, settings::STORAGE, &config.to_value()).await?;
    Ok(config)
}

/// Write, read back and remove one object, against a configuration that need not
/// be saved yet. The error names the step that failed.
pub async fn test(db: &Db, default_dir: &std::path::Path, config: StorageConfig) -> Result<()> {
    let config = resolve(db, config).await?;
    Files::probe(&config, default_dir).await
}
