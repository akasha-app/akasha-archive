use crate::error::Result;
use crate::paths::create_private_dir;
use crate::text::identity_name;
use serde::{Deserialize, Serialize};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::time::UNIX_EPOCH;

const EXTENSION: &str = "jsonl";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub(crate) enum Decision {
    Mark {
        doc: String,
        facet: String,
        value: String,
        mark: String,
    },
    Unmark {
        doc: String,
        facet: String,
        value: Option<String>,
        mark: String,
    },
    Pair {
        a: String,
        b: String,
        state: Option<String>,
    },
    Alias {
        topic: String,
        alias: String,
    },
    Unalias {
        topic: String,
        alias: String,
    },
    Identify {
        path: String,
        id: String,
    },
    /// An identity given to a file that had none. It is a guess from the
    /// files present on one computer, so it yields to any other placement.
    Assume {
        path: String,
        id: String,
    },
    /// A document that was no longer at `path`. One known to be elsewhere
    /// has only moved.
    Retire {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
    },
    /// Someone moved the document to the trash. `into` names the document
    /// that answers for it from then on.
    Discard {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        into: Option<String>,
    },
    Restore {
        id: String,
    },
}

impl Decision {
    /// The file it is kept in: that of the document it is about.
    fn file_name(&self) -> String {
        let doc = match self {
            Self::Mark { doc, .. } | Self::Unmark { doc, .. } => doc,
            Self::Pair { a, b, .. } => a.min(b),
            Self::Identify { id, .. }
            | Self::Assume { id, .. }
            | Self::Retire { id, .. }
            | Self::Discard { id, .. }
            | Self::Restore { id } => id,
            Self::Alias { .. } | Self::Unalias { .. } => return format!("aliases.{EXTENSION}"),
        };
        format!("{}.{EXTENSION}", identity_name(doc))
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub at: i64,
    pub by: String,
    #[serde(flatten)]
    pub decision: Decision,
}

impl Entry {
    pub fn line(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

pub(crate) struct JournalFile {
    pub name: String,
    pub stamp: String,
    path: PathBuf,
}

impl JournalFile {
    /// The complete lines, and whether the file ended with one. A folder
    /// that is still synchronizing can show the beginning of a line.
    pub fn lines(&self) -> Result<(Vec<String>, bool)> {
        let text = String::from_utf8_lossy(&std::fs::read(&self.path)?).into_owned();
        let complete = text.is_empty() || text.ends_with('\n');
        let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
        lines.pop();
        lines.retain(|line| !line.trim().is_empty());
        Ok((lines, complete))
    }
}

/// The decisions every computer shares through the archive directory, one
/// file for each document. A service that synchronizes the directory can set
/// a second version of a file aside under another name. Every file here is
/// read whatever its name, so both versions count.
pub(crate) struct Journal {
    dir: PathBuf,
}

impl Journal {
    pub fn open(dir: PathBuf) -> Result<Self> {
        create_private_dir(&dir)?;
        Ok(Self::at(dir))
    }

    /// A journal that is only read, so a missing directory stays missing.
    pub fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn append(&self, entry: &Entry) -> Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(self.dir.join(entry.decision.file_name()))?;
        let mut text = entry.line() + "\n";
        if file.metadata()?.len() > 0 {
            let mut last = [0u8; 1];
            file.seek(SeekFrom::End(-1))?;
            file.read_exact(&mut last)?;
            if last != *b"\n" {
                // An append that was cut short must not swallow this one.
                text.insert(0, '\n');
            }
        }
        file.write_all(text.as_bytes())?;
        file.sync_data()?;
        Ok(())
    }

    pub fn files(&self) -> Result<Vec<JournalFile>> {
        let mut files = Vec::new();
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            // Nobody decided anything yet in an archive that is only read.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(files),
            Err(e) => return Err(e.into()),
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || path.extension() != Some(EXTENSION.as_ref()) {
                continue;
            }
            let metadata = entry.metadata()?;
            let modified = metadata
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos());
            files.push(JournalFile {
                name,
                stamp: format!("{}:{modified}", metadata.len()),
                path,
            });
        }
        files.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(files)
    }
}
