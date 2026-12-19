use crate::archive::inside_archive;
use crate::error::{ArchiveError, Result};
use crate::paths::create_private_dir;
use crate::text::{sha256_hex, written_identity};
use std::io::Write;
use std::path::{Path, PathBuf};

/// A document someone removed. Its file keeps the path it had in the archive
/// below a folder named after its identity, so the folder alone tells what
/// is there and where it belongs.
pub(crate) struct Trashed {
    pub id: String,
    pub path: String,
    pub file: PathBuf,
    pub bytes: Vec<u8>,
}

pub(crate) struct Trash {
    dir: PathBuf,
}

fn folder_name(id: &str) -> String {
    let generated = (25..=32).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    if generated {
        id.to_string()
    } else {
        // An identity written by hand can hold anything, even a path.
        sha256_hex(id.as_bytes())
    }
}

/// Links are not followed: restoring through one would take a file from
/// outside the archive.
fn first_document(folder: &Path) -> Option<PathBuf> {
    if !std::fs::symlink_metadata(folder).ok()?.is_dir() {
        return None;
    }
    let mut entries: Vec<_> = std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|e| Some((e.path(), e.file_type().ok()?)))
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries.into_iter().find_map(|(path, kind)| {
        if kind.is_dir() {
            first_document(&path)
        } else {
            let markdown = path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("md"));
            (kind.is_file() && markdown).then_some(path)
        }
    })
}

/// Not a rename: that would overwrite a file another program wrote there a
/// moment ago.
fn place(file: &Path, bytes: &[u8], to: &Path) -> Result<()> {
    let taken = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::AlreadyExists => {
            ArchiveError::InvalidDestination("a file already exists there".into())
        }
        _ => e.into(),
    };
    if let Err(error) = std::fs::hard_link(file, to) {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            return Err(taken(error));
        }
        // Some file systems have no links.
        let mut new = std::fs::File::create_new(to).map_err(taken)?;
        if let Err(error) = new.write_all(bytes).and_then(|()| new.sync_data()) {
            drop(new);
            let _ = std::fs::remove_file(to);
            return Err(error.into());
        }
    }
    std::fs::remove_file(file)?;
    Ok(())
}

impl Trash {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn document(&self, name: &str) -> Option<PathBuf> {
        if self.dir.is_symlink() {
            return None;
        }
        first_document(&self.dir.join(name))
    }

    fn entry(&self, name: &str) -> Result<Option<Trashed>> {
        let folder = self.dir.join(name);
        let Some(file) = self.document(name) else {
            return Ok(None);
        };
        let bytes = std::fs::read(&file)?;
        let path = file
            .strip_prefix(&folder)
            .unwrap_or(&file)
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        Ok(Some(Trashed {
            id: written_identity(&bytes).unwrap_or_else(|| name.to_string()),
            path,
            file,
            bytes,
        }))
    }

    pub fn find(&self, id: &str) -> Result<Option<Trashed>> {
        self.entry(&folder_name(id))
    }

    pub fn holds(&self, id: &str) -> bool {
        self.document(&folder_name(id)).is_some()
    }

    pub fn all(&self) -> Result<Vec<Trashed>> {
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.into()),
        };
        let mut found = Vec::new();
        for entry in entries.flatten() {
            found.extend(self.entry(&entry.file_name().to_string_lossy())?);
        }
        Ok(found)
    }

    pub fn take(&self, id: &str, path: &str, from: &Path) -> Result<PathBuf> {
        if self.holds(id) {
            return Err(ArchiveError::AmbiguousCopy);
        }
        let relative = Path::new(&folder_name(id)).join(path);
        if self.dir.is_symlink() {
            return Err(ArchiveError::InvalidDestination(
                "the trash is a link that may leave the archive".into(),
            ));
        }
        inside_archive(&self.dir, &relative)?;
        let to = self.dir.join(relative);
        if to.symlink_metadata().is_ok() {
            return Err(ArchiveError::AmbiguousCopy);
        }
        create_private_dir(to.parent().unwrap_or(&self.dir))?;
        std::fs::rename(from, &to)?;
        Ok(to)
    }

    pub fn put_back(&self, trashed: &Trashed, to: &Path) -> Result<()> {
        place(&trashed.file, &trashed.bytes, to)?;
        // Only what is empty goes: a synchronizing service may have left
        // another version in the folder.
        let mut folder = trashed.file.parent();
        while let Some(dir) = folder.filter(|dir| *dir != self.dir) {
            if std::fs::remove_dir(dir).is_err() {
                break;
            }
            folder = dir.parent();
        }
        Ok(())
    }

    pub fn erase(&self, id: &str) -> Result<()> {
        std::fs::remove_dir_all(self.dir.join(folder_name(id)))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn putting_a_document_back_never_replaces_a_file_that_just_appeared() {
        let dir = tempfile::tempdir().unwrap();
        let trash = Trash::new(dir.path().join("trash"));
        let place = dir.path().join("Note.md");
        std::fs::write(&place, "trashed").unwrap();
        trash.take("note", "Note.md", &place).unwrap();
        std::fs::write(&place, "newcomer").unwrap();
        let trashed = trash.find("note").unwrap().unwrap();
        assert!(trash.put_back(&trashed, &place).is_err());
        assert_eq!(std::fs::read_to_string(&place).unwrap(), "newcomer");
        assert!(trash.holds("note"));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_the_trash_does_not_lead_outside() {
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("Private.md"), "private").unwrap();
        let folder = dir.path().join("trash").join(folder_name("note"));
        std::fs::create_dir_all(&folder).unwrap();
        std::os::unix::fs::symlink(&outside, folder.join("Link")).unwrap();
        std::os::unix::fs::symlink(outside.join("Private.md"), folder.join("Link.md")).unwrap();
        std::os::unix::fs::symlink(&outside, dir.path().join("trash/linked")).unwrap();
        let trash = Trash::new(dir.path().join("trash"));
        assert!(!trash.holds("note"));
        assert!(trash.all().unwrap().is_empty());

        let note = dir.path().join("Private.md");
        std::fs::write(&note, "note").unwrap();
        assert!(trash.take("note", "Link/Private.md", &note).is_err());
        assert!(trash.take("note", "Link.md", &note).is_err());
        assert!(note.exists());
        assert_eq!(
            std::fs::read_to_string(outside.join("Private.md")).unwrap(),
            "private"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_trash_that_is_itself_a_link_is_not_used() {
        let dir = tempfile::tempdir().unwrap();
        let outside = Trash::new(dir.path().join("outside"));
        let note = dir.path().join("Note.md");
        std::fs::write(&note, "other").unwrap();
        outside.take("other", "Other.md", &note).unwrap();
        std::fs::write(&note, "note").unwrap();
        std::os::unix::fs::symlink(dir.path().join("outside"), dir.path().join("trash")).unwrap();
        let trash = Trash::new(dir.path().join("trash"));
        assert!(trash.take("note", "Note.md", &note).is_err());
        assert!(note.exists());
        assert!(!trash.holds("other"));
        assert!(trash.all().unwrap().is_empty());
    }
}
