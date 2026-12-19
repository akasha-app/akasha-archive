use crate::error::Result;
use crate::paths::create_private_dir;
use serde::{Deserialize, Serialize};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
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

/// The decisions every computer shares through the archive directory. Each
/// computer appends to a file of its own, so a service that synchronizes the
/// directory never has two versions of one file to choose between.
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

    fn path(&self, writer: &str) -> PathBuf {
        self.dir.join(format!("{writer}.{EXTENSION}"))
    }

    pub fn has(&self, writer: &str) -> bool {
        // iCloud Drive on older macOS versions replaces a file it evicted
        // with a hidden placeholder of this name.
        let evicted = self.dir.join(format!(".{writer}.{EXTENSION}.icloud"));
        self.path(writer).exists() || evicted.exists()
    }

    pub fn create(&self, writer: &str, entries: &[Entry]) -> Result<()> {
        let staged = self.dir.join(format!(".{writer}.staged"));
        let text: String = entries.iter().map(|e| e.line() + "\n").collect();
        std::fs::write(&staged, text)?;
        std::fs::rename(&staged, self.path(writer))?;
        Ok(())
    }

    pub fn append(&self, entry: &Entry) -> Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(self.path(&entry.by))?;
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
        for entry in std::fs::read_dir(&self.dir)?.flatten() {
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

/// The state this computer keeps for an archive directory. It is named after
/// the journal it writes, so a directory that was deleted and made anew does
/// not inherit what the previous one was told.
pub(crate) fn known_writer(states: &Path, journal: &Journal) -> Result<Option<String>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(states)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(writer) = name.strip_suffix(".sqlite3")
            && journal.has(writer)
        {
            found.push((entry.metadata()?.modified().ok(), writer.to_string()));
        }
    }
    Ok(found.into_iter().max().map(|(_, writer)| writer))
}
