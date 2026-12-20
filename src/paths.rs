use crate::error::{ArchiveError, Result};
use crate::text::sha256_hex;
use std::fs::File;
use std::path::{Path, PathBuf};

/// Where Archive keeps what is its own, and what `~` stands for in its
/// settings. The settings can name another folder for the documents.
#[derive(Debug, Clone)]
pub struct Paths {
    akasha: PathBuf,
    home: PathBuf,
}

impl Paths {
    pub fn new(akasha: impl Into<PathBuf>, home: impl Into<PathBuf>) -> Self {
        Self {
            akasha: akasha.into(),
            home: home.into(),
        }
    }

    pub fn from_env() -> Result<Self> {
        let home = std::env::var_os("AKASHA_HOME")
            .map(PathBuf::from)
            .or_else(std::env::home_dir)
            .unwrap_or_default();
        let akasha = match std::env::var_os("AKASHA_DIR") {
            Some(dir) => PathBuf::from(dir),
            None => home.join(".local/share/akasha"),
        };
        if !akasha.is_absolute() {
            return Err(ArchiveError::Configuration(
                "AKASHA_DIR must be an absolute path".into(),
            ));
        }
        Ok(Self::new(akasha, home))
    }

    pub(crate) fn akasha(&self) -> &Path {
        &self.akasha
    }

    pub(crate) fn home(&self) -> &Path {
        &self.home
    }

    pub(crate) fn component(&self) -> PathBuf {
        self.akasha.join("archive")
    }

    pub(crate) fn settings(&self) -> PathBuf {
        self.component().join("config.toml")
    }

    pub(crate) fn own_data(&self) -> PathBuf {
        self.component().join("data")
    }

    pub(crate) fn cache(&self) -> PathBuf {
        self.component().join("cache")
    }

    pub(crate) fn local(&self) -> PathBuf {
        self.component().join("local")
    }

    /// The index of the documents Archive writes, kept in `data`.
    pub(crate) fn index_dir(&self, data: &Path) -> PathBuf {
        self.cache().join("index").join(key(data))
    }

    /// Holds the indexes of the references, each in a folder of its own.
    pub(crate) fn references_dir(&self) -> PathBuf {
        self.cache().join("references")
    }

    pub(crate) fn reference_index_dir(&self, folder: &Path) -> PathBuf {
        self.references_dir().join(key(folder))
    }

    #[cfg(feature = "local-search")]
    pub(crate) fn models_dir(&self) -> PathBuf {
        self.cache().join("models")
    }
}

fn key(folder: &Path) -> String {
    sha256_hex(folder.to_string_lossy().as_bytes())[..16].to_string()
}

pub(crate) fn create_private_dir(path: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

pub(crate) fn own_private_dir(path: &Path) -> std::io::Result<()> {
    create_private_dir(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if std::fs::metadata(path)?.permissions().mode() & 0o077 != 0 {
            // Not an error when it fails: some file systems have no
            // permissions to change, and the archive must still open there.
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
        }
    }
    Ok(())
}

/// Waits until no other command holds this file, and keeps others waiting
/// until it is dropped. None where the file system has no locks.
pub(crate) fn turn(file: &Path) -> Option<File> {
    let file = File::create(file).ok()?;
    file.lock().ok()?;
    Some(file)
}
