use crate::error::{ArchiveError, Result};
use crate::text::sha256_hex;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Paths {
    data: PathBuf,
    archive: PathBuf,
}

impl Paths {
    pub fn new(data: impl Into<PathBuf>, archive: impl Into<PathBuf>) -> Self {
        Self {
            data: data.into(),
            archive: archive.into(),
        }
    }

    pub fn from_env() -> Result<Self> {
        let data = match std::env::var_os("AKASHA_DATA") {
            Some(value) => absolute("AKASHA_DATA", PathBuf::from(value))?,
            None => {
                let home = std::env::var_os("HOME")
                    .ok_or_else(|| ArchiveError::Configuration("HOME is not set".into()))?;
                PathBuf::from(home).join(".local/share/akasha")
            }
        };
        let archive = match std::env::var_os("AKASHA_ARCHIVE") {
            Some(value) => absolute("AKASHA_ARCHIVE", PathBuf::from(value))?,
            None => data.join("archive"),
        };
        Ok(Self::new(data, archive))
    }

    pub fn archive_dir(&self) -> &Path {
        &self.archive
    }

    pub fn index_dir(&self) -> PathBuf {
        self.indexes_dir().join(self.archive_key())
    }

    fn archive_key(&self) -> String {
        sha256_hex(self.archive.to_string_lossy().as_bytes())[..16].to_string()
    }

    pub(crate) fn indexes_dir(&self) -> PathBuf {
        self.data.join("archive-index")
    }

    #[cfg(feature = "local-search")]
    pub(crate) fn models_dir(&self) -> PathBuf {
        self.data.join("archive-models")
    }

    pub(crate) fn states_dir(&self) -> PathBuf {
        self.data.join("archive-state")
    }

    pub(crate) fn state_dir(&self) -> PathBuf {
        self.states_dir().join(self.archive_key())
    }

    pub(crate) fn settings(&self) -> PathBuf {
        self.data.join("records.json")
    }

    pub(crate) fn data_dir(&self) -> &Path {
        &self.data
    }

    /// Holds what is needed to read the archives of other records, each in
    /// a folder of its own.
    pub(crate) fn records_dir(&self) -> PathBuf {
        self.data.join("archive-records")
    }

    pub(crate) fn trash_dir(&self) -> PathBuf {
        self.metadata_dir().join("trash")
    }

    pub(crate) fn metadata_dir(&self) -> PathBuf {
        self.archive.join(".akasha")
    }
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

fn absolute(name: &str, path: PathBuf) -> Result<PathBuf> {
    if path.as_os_str().is_empty() || !path.is_absolute() {
        return Err(ArchiveError::Configuration(format!(
            "{name} must be an absolute directory"
        )));
    }
    Ok(path)
}
