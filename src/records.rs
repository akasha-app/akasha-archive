//! The list of other secretaries whose records may be read.
use crate::error::{ArchiveError, Result};
use crate::paths::Paths;
use crate::text::sha256_hex;
use serde::Deserialize;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Settings {
    version: i64,
    pub name: Option<String>,
    #[serde(default)]
    pub read: BTreeMap<String, Folders>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Folders {
    cortex: Option<PathBuf>,
    pub archive: Option<PathBuf>,
}

/// Follows links as far as the path exists, so that two spellings of a
/// folder compare equal before it is created.
fn resolved(path: &Path) -> PathBuf {
    match (path.canonicalize(), path.parent(), path.file_name()) {
        (Ok(path), _, _) => path,
        (_, Some(parent), Some(name)) => resolved(parent).join(name),
        // It ends in `..`, below a folder that is yet to be created.
        (_, Some(parent), None) => {
            let mut path = resolved(parent);
            path.pop();
            path
        }
        _ => path.to_path_buf(),
    }
}

fn is_name(name: &str) -> bool {
    !name.trim().is_empty() && !name.contains(['/', ':'])
}

fn unusable() -> ArchiveError {
    ArchiveError::Configuration("records.json cannot be used".into())
}

impl Settings {
    /// Without the file there are no other records.
    pub fn read(paths: &Paths) -> Result<Self> {
        let bytes = match std::fs::read(paths.settings()) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(_) => return Err(unusable()),
        };
        serde_json::from_slice::<Self>(&bytes)
            .ok()
            .filter(|settings| settings.is_valid() && settings.leaves_alone(paths))
            .ok_or_else(unusable)
    }

    fn folders(&self) -> impl Iterator<Item = &PathBuf> {
        self.read
            .values()
            .flat_map(|folders| folders.cortex.iter().chain(&folders.archive))
    }

    fn is_valid(&self) -> bool {
        let own = self.name.as_deref();
        self.version == 1
            && own.is_some_and(|own| is_name(own) && !self.read.contains_key(own))
            && self.read.iter().all(|(name, folders)| {
                is_name(name) && (folders.cortex.is_some() || folders.archive.is_some())
            })
            && self.folders().all(|folder| folder.is_absolute())
    }

    /// Whether nothing Archive writes for itself ends up in a folder that
    /// is only to be read, and the other way round.
    fn leaves_alone(&self, paths: &Paths) -> bool {
        let own = [paths.archive_dir(), paths.data_dir()].map(resolved);
        self.folders().map(|folder| resolved(folder)).all(|folder| {
            own.iter()
                .all(|own| !folder.starts_with(own) && !own.starts_with(&folder))
        })
    }
}

/// Where the index of another archive is kept. Another folder is another
/// archive, even under the same name.
pub(crate) fn index_of(paths: &Paths, name: &str, folder: &Path) -> PathBuf {
    let label = json!([name, folder.to_string_lossy()]).to_string();
    paths.records_dir().join(sha256_hex(label.as_bytes()))
}

/// Whether this command named the folder. Whatever else lies there was put
/// there by the person.
fn is_ours(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Whether Windows kept a file because another command has it open. The
/// standard library has no kind for this error.
fn is_in_use(error: &std::io::Error) -> bool {
    const SHARING_VIOLATION: i32 = 32;
    cfg!(windows) && error.raw_os_error() == Some(SHARING_VIOLATION)
}

/// Deletes what was kept of archives that are no longer read.
pub(crate) fn prune(paths: &Paths, keep: &BTreeSet<PathBuf>) -> Result<()> {
    let base = paths.records_dir();
    let (own, others) = (resolved(paths.archive_dir()), resolved(&base));
    if own.starts_with(&others) || others.starts_with(&own) {
        return Err(ArchiveError::Configuration(
            "the archive meets the folder for other records".into(),
        ));
    }
    if base.is_symlink() {
        return Err(ArchiveError::Configuration(
            "the folder for other records is a link".into(),
        ));
    }
    let entries = match std::fs::read_dir(&base) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    for entry in entries {
        let path = entry?.path();
        if keep.contains(&path) || !is_ours(&path) {
            continue;
        }
        let gone = if path.is_dir() && !path.is_symlink() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        match gone {
            // Another command cleans up at the same time, or still reads the
            // index, and then the next command deletes it.
            Err(e) if e.kind() != std::io::ErrorKind::NotFound && !is_in_use(&e) => {
                return Err(e.into());
            }
            _ => {}
        }
    }
    Ok(())
}

/// The ID in a reference to a document of the record `name`.
pub(crate) fn cited<'a>(name: &str, reference: &'a str) -> Option<&'a str> {
    reference.strip_prefix(name)?.strip_prefix("/archive:")
}
