//! The archives that are only read, beside the own one.
use super::{Archive, Collection, Request};
use crate::error::{ArchiveError, Result};
use crate::paths::{Paths, own_private_dir};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

struct Reference {
    name: String,
    folder: PathBuf,
    index_dir: PathBuf,
    state: State,
}

enum State {
    /// No request needed it yet.
    Closed,
    /// Its folder is not there, which is nothing to report.
    Away,
    Unreadable,
    Open {
        collection: Box<Collection>,
        /// Whether every file in it could be read.
        whole: bool,
    },
}

impl Reference {
    fn follow(&self) -> Result<State> {
        if std::fs::metadata(&self.folder).is_err_and(|e| e.kind() == ErrorKind::NotFound) {
            return Ok(State::Away);
        }
        let (folder, index_dir) = (self.folder.clone(), self.index_dir.clone());
        Ok(match Collection::follow(&self.name, folder, index_dir)? {
            Some((collection, whole)) => State::Open {
                collection: Box::new(collection),
                whole,
            },
            None => State::Unreadable,
        })
    }
}

pub(super) struct References(Vec<Reference>);

/// The reference to a document of another archive.
pub(super) fn qualified(name: &str, id: &str) -> String {
    format!("{name}/{id}")
}

/// Whether Windows kept a file because another command has it open. The
/// standard library has no kind for this error.
fn is_in_use(error: &std::io::Error) -> bool {
    const SHARING_VIOLATION: i32 = 32;
    cfg!(windows) && error.raw_os_error() == Some(SHARING_VIOLATION)
}

/// Deletes the indexes of archives that are no longer read.
fn prune(dir: &Path, keep: &BTreeSet<&PathBuf>) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if keep.contains(&path) {
            continue;
        }
        let gone = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        match gone {
            // Another command cleans up at the same time, or still reads the
            // index, and then the next command deletes it.
            Err(e) if e.kind() != ErrorKind::NotFound && !is_in_use(&e) => return Err(e.into()),
            _ => {}
        }
    }
    Ok(())
}

impl References {
    pub fn new(folders: BTreeMap<String, PathBuf>, paths: &Paths) -> Result<Self> {
        let references: Vec<Reference> = folders
            .into_iter()
            .map(|(name, folder)| Reference {
                name,
                index_dir: paths.reference_index_dir(&folder),
                folder,
                state: State::Closed,
            })
            .collect();
        let dir = paths.references_dir();
        own_private_dir(&dir)?;
        prune(&dir, &references.iter().map(|r| &r.index_dir).collect())?;
        Ok(Self(references))
    }

    /// Reads one reference or all of them, each once per command.
    pub fn open(&mut self, name: Option<&str>) -> Result<()> {
        for reference in &mut self.0 {
            let wanted = name.is_none_or(|name| name == reference.name);
            if wanted && matches!(reference.state, State::Closed) {
                reference.state = reference.follow()?;
            }
        }
        Ok(())
    }

    /// The name a reference to a document begins with and what the document
    /// is called there, unless it is one of the own archive.
    fn split<'a>(&self, reference: &'a str) -> Option<(&'a str, &'a str)> {
        let (name, id) = reference.split_once('/')?;
        self.0.iter().any(|r| r.name == name).then_some((name, id))
    }

    /// Refuses a change that names a document of a reference.
    pub fn refuse_foreign(&self, request: &Request) -> Result<()> {
        for key in ["reference", "original", "related", "pair", "references"] {
            let named = match request.0.get(key) {
                Some(Value::Array(items)) => items.as_slice(),
                Some(one) => std::slice::from_ref(one),
                None => &[],
            };
            let mut named = named.iter().filter_map(Value::as_str);
            if named.any(|reference| self.split(reference).is_some()) {
                return Err(ArchiveError::ForeignRecord);
            }
        }
        for key in ["sources", "parts"] {
            let parts = request.0.get(key).and_then(Value::as_array);
            for part in parts.into_iter().flatten() {
                if let Value::Object(part) = part {
                    self.refuse_foreign(&Request(part.clone()))?;
                }
            }
        }
        Ok(())
    }
}

impl Archive {
    /// The opened archives, the own one first.
    pub(super) fn collections(&self) -> Vec<&Collection> {
        let others = self.references.0.iter().filter_map(|r| match &r.state {
            State::Open { collection, .. } => Some(&**collection),
            _ => None,
        });
        std::iter::once(&self.own).chain(others).collect()
    }

    /// One archive that was opened before. Without a name it is the own one.
    pub(super) fn collection(&self, name: Option<&str>) -> Result<&Collection> {
        let Some(name) = name else {
            return Ok(&self.own);
        };
        self.collections()
            .into_iter()
            .find(|collection| collection.record.as_deref() == Some(name))
            .ok_or(ArchiveError::UnreadableReference)
    }

    /// The archive a request starts from, opened, and the request with the
    /// reference as that archive knows it.
    pub(super) fn start(&mut self, request: &Request) -> Result<(Option<String>, Request)> {
        let mut inner = Request(request.0.clone());
        let Some((name, id)) = request
            .str("reference")?
            .and_then(|reference| self.references.split(reference))
        else {
            return Ok((None, inner));
        };
        inner.0.insert("reference".into(), json!(id));
        self.references.open(Some(name))?;
        Ok((Some(name.to_string()), inner))
    }

    /// Names the references the answer lacks, in whole or in part: all that
    /// are, or the one it comes from.
    pub(super) fn report_unreadable(&self, from: Option<&str>, response: &mut Value) {
        let lacking: Vec<&str> = self
            .references
            .0
            .iter()
            .filter(|r| from.is_none_or(|name| name == r.name))
            .filter(|r| {
                matches!(
                    r.state,
                    State::Unreadable | State::Open { whole: false, .. }
                )
            })
            .map(|r| r.name.as_str())
            .collect();
        if !lacking.is_empty() {
            response["unreadable"] = json!(lacking);
        }
    }
}
