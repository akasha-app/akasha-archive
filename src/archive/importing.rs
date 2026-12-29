use super::{Archive, Request, inside_archive, new_id, relative_destination, slash};
use crate::error::{ArchiveError, Result};
use crate::text;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::path::{Path, PathBuf};

/// The hints of a save that can hold for every document of a folder.
const COMMON_HINTS: [&str; 3] = ["kind", "topics", "tags"];

#[derive(Default)]
struct Found {
    /// Paths relative to the folder, with their text.
    files: Vec<(String, String)>,
    skipped: Vec<Value>,
}

fn skipped(source: &str, reason: &str) -> Value {
    json!({ "source": source, "reason": reason })
}

/// The folder to import. One that overlaps the archive would file what is
/// filed already, or Archive's own data.
fn folder_outside(root: &Path, folder: &str) -> Result<PathBuf> {
    let refused = |why: &str| ArchiveError::InvalidFolder(why.into());
    let folder = Path::new(folder);
    if !folder.is_absolute() {
        return Err(refused("give its absolute path"));
    }
    let folder = folder
        .canonicalize()
        .ok()
        .filter(|f| f.is_dir())
        .ok_or_else(|| refused("there is no such folder, or it cannot be read"))?;
    let root = root.canonicalize()?;
    if folder.starts_with(&root) || root.starts_with(&folder) {
        return Err(refused("it holds the archive or lies inside it"));
    }
    Ok(folder)
}

/// Links are not followed: they can lead out of the folder or around in it.
fn markdown_in(folder: &Path) -> Found {
    let mut found = Found::default();
    let mut pending = vec![PathBuf::new()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(folder.join(&dir)) else {
            found.skipped.push(skipped(&slash(&dir), "unreadable"));
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let relative = dir.join(&name);
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                pending.push(relative);
            } else if kind.is_file() && name.to_lowercase().ends_with(".md") {
                let source = slash(&relative);
                match std::fs::read_to_string(entry.path()) {
                    Ok(text) => found.files.push((source, text)),
                    Err(_) => found.skipped.push(skipped(&source, "unreadable")),
                }
            }
        }
    }
    found.files.sort();
    found
}

fn prose(text: &str) -> &str {
    text::parse(text).body.trim()
}

impl Archive {
    pub(super) fn import(&mut self, request: &Request) -> Result<Value> {
        let confirmed = match request.0.get("confirmed") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(confirmed)) => *confirmed,
            Some(_) => return Err(ArchiveError::malformed("confirmed must be true or false")),
        };
        let root = self.own.root().to_path_buf();
        let folder = folder_outside(&root, request.required("folder")?)?;
        let destination = match request.str("destination")? {
            Some(destination) => destination.to_string(),
            None => folder
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
        };
        let destination = relative_destination(&destination)?;
        for hint in ["topics", "tags"] {
            request.strings(hint)?;
        }
        request.str("kind")?;

        self.own.scan()?;
        // The text decides, because a file elsewhere has no reference, and
        // its name says little: many folders hold a README.
        let mut kept: HashMap<String, Option<String>> = self
            .own
            .index
            .docs()?
            .into_iter()
            .map(|doc| (doc.body.trim().to_string(), Some(doc.id)))
            .collect();
        let Found { files, mut skipped } = markdown_in(&folder);
        let destination = self.free_folder(&destination, &files)?;
        let mut documents = Vec::new();
        for (source, text) in files {
            let slot = match kept.entry(prose(&text).to_string()) {
                Entry::Occupied(known) => {
                    let mut entry = self::skipped(&source, "kept");
                    if let Some(reference) = known.get() {
                        entry["reference"] = json!(reference);
                    }
                    skipped.push(entry);
                    continue;
                }
                Entry::Vacant(slot) => slot,
            };
            let filed = if confirmed {
                self.import_one(request, &destination, &source, text)
            } else {
                relative_destination(&slash(&destination.join(&source))).and_then(|wanted| {
                    inside_archive(&root, &wanted)?;
                    Ok(json!({ "relative_path": slash(&wanted) }))
                })
            };
            match filed {
                Ok(mut entry) => {
                    slot.insert(None);
                    entry["source"] = json!(source);
                    documents.push(entry);
                }
                Err(error) => skipped.push(self::skipped(&source, error.code())),
            }
        }
        // Only now, because a document can link to one filed after it.
        for document in &mut documents {
            if let Some(reference) = document["reference"].as_str() {
                document["unresolved_links"] = json!(self.own.unresolved(reference)?);
            }
        }
        Ok(json!({
            "imported": confirmed,
            "documents": documents,
            "skipped": skipped,
        }))
    }

    /// The folder, or the first one numbered after it, where no other document
    /// has the place of one of the files. Renaming single files instead would
    /// lead links between them to the documents that had the names before.
    fn free_folder(&self, wanted: &Path, files: &[(String, String)]) -> Result<PathBuf> {
        let mut folder = wanted.to_path_buf();
        let mut n = 2;
        while self.has_others_in(&folder, files)? {
            let name = wanted.file_name().unwrap_or_default().to_string_lossy();
            folder = wanted.with_file_name(format!("{name} {n}"));
            n += 1;
        }
        Ok(folder)
    }

    fn has_others_in(&self, folder: &Path, files: &[(String, String)]) -> Result<bool> {
        for (source, text) in files {
            let path = folder.join(source);
            if self.own.root().join(&path).exists() {
                let there = self.own.index.doc_at(&slash(&path))?;
                if there.is_none_or(|doc| doc.body.trim() != prose(text)) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn import_one(
        &mut self,
        request: &Request,
        destination: &Path,
        source: &str,
        text: String,
    ) -> Result<Value> {
        let says_its_kind = text::field(text::parse(&text).front, "kind").is_some();
        let mut save = json!({
            "text": text,
            "destination": slash(&destination.join(source)),
        });
        for hint in COMMON_HINTS {
            if let Some(value) = request.0.get(hint)
                && !(hint == "kind" && says_its_kind)
            {
                save[hint] = value.clone();
            }
        }
        let saved = self.save(&Request::new(save)?, &new_id()?)?;
        let mut entry = json!({
            "reference": saved["reference"],
            "relative_path": saved["relative_path"],
        });
        if let Some(remaining) = saved.get("remaining") {
            entry["remaining"] = remaining.clone();
        }
        Ok(entry)
    }
}
