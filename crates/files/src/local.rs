//! The local-disk backend: one directory, and a key becomes a path under it.

use std::path::{Component, Path, PathBuf};

use lazypock_core::{Error, Result};

/// Files on local disk rooted at one directory.
#[derive(Clone, Debug)]
pub struct Local {
    root: PathBuf,
}

impl Local {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Local { root: root.into() }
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
        let mut temp = path.clone().into_os_string();
        temp.push(".part");
        let temp = PathBuf::from(temp);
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
        let Ok(path) = self.path(key) else { return };
        match tokio::fs::remove_file(&path).await {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => tracing::warn!(key, error = %e, "could not remove a stored file"),
        }
    }
}

fn io(e: std::io::Error) -> Error {
    Error::Internal(format!("storage: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_cannot_leave_the_root() {
        let files = Local::new("/tmp/files");
        assert!(files.path("a/b.webp").is_ok());
        assert!(files.path("../etc/passwd").is_err());
        assert!(files.path("/etc/passwd").is_err());
        assert!(files.path("").is_err());
    }
}
