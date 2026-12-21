use super::references::qualified;
use super::{Archive, Request, exchange, slash};
use crate::browse::{self, Existing};
use crate::erasure::{contains, cut, cuts, format_cuts};
use crate::error::{ArchiveError, Result};
use crate::store::Kept;
use crate::text::{sha256_hex, written_identity};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A file of writing: a document, a copy awaiting review, a page someone
/// edited, or a document in the trash.
struct Held {
    place: &'static str,
    file: PathBuf,
    relative: String,
    bytes: Vec<u8>,
    reference: Option<String>,
}

/// What Erase can cut, and what it could not search.
struct Found {
    held: Vec<Held>,
    /// Each names the document it is when Archive knows it, never its path,
    /// which could hold the text.
    unreadable: Vec<Value>,
}

fn unreadable(reference: Option<String>) -> Value {
    match reference {
        Some(reference) => json!({ "in": "unreadable", "reference": reference }),
        None => json!({ "in": "unreadable" }),
    }
}

fn short(bytes: &[u8]) -> String {
    sha256_hex(bytes)[..16].to_string()
}

/// The Markdown files below `root` that are not hidden, as a scan sees them,
/// and the paths of the files and folders that could not be read. Links are
/// not followed, so nothing outside the archive is cut.
/// A path in the archive, the file, and its bytes.
type File = (String, PathBuf, Vec<u8>);

fn markdown_files(root: &Path) -> (Vec<File>, Vec<String>) {
    let mut found = Vec::new();
    let mut missed = Vec::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(dir) = pending.pop() {
        let entries = match std::fs::read_dir(root.join(&dir)) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                missed.push(slash(&dir));
                continue;
            }
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let relative = dir.join(&name);
            if kind.is_dir() {
                pending.push(relative);
            } else if kind.is_file() && name.to_lowercase().ends_with(".md") {
                match std::fs::read(entry.path()) {
                    Ok(bytes) => found.push((slash(&relative), entry.path(), bytes)),
                    Err(_) => missed.push(slash(&relative)),
                }
            }
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    missed.sort();
    (found, missed)
}

/// The folder of the trash a file in it belongs to.
fn trash_folder(relative: &str) -> Option<PathBuf> {
    Path::new(relative)
        .components()
        .next()
        .map(|c| PathBuf::from(c.as_os_str()))
}

impl Archive {
    pub(super) fn erase(&mut self, request: &Request) -> Result<Value> {
        match (request.str("find")?, request.0.get("ids")) {
            (Some(text), None) if !text.is_empty() => self.find_to_erase(text),
            (None, Some(_)) => self.erase_ids(&request.strings("ids")?),
            _ => Err(ArchiveError::malformed(
                "erase takes a text to find, or the ids found for it",
            )),
        }
    }

    fn found(&self) -> Result<Found> {
        let root = self.own.root();
        let mut found = Found {
            held: Vec::new(),
            unreadable: Vec::new(),
        };
        let (files, missed) = markdown_files(root);
        for relative in missed {
            let reference = self.own.index.doc_at(&relative)?.map(|doc| doc.id);
            found.unreadable.push(unreadable(reference));
        }
        // None are known when their folder cannot be read, and then each is
        // taken for a document.
        let pages: Vec<String> = browse::written(root)
            .unwrap_or_default()
            .iter()
            .map(|p| slash(p))
            .collect();
        for (relative, file, bytes) in files {
            // A page Archive wrote is written anew from the documents, unless
            // someone moved it where pages are not written.
            if pages.contains(&relative)
                && matches!(browse::existing(&file)?, Existing::Untouched(_))
            {
                continue;
            }
            let reference = match written_identity(&bytes) {
                Some(id) => Some(id),
                None => self.own.index.doc_at(&relative)?.map(|doc| doc.id),
            };
            found.held.push(Held {
                place: "document",
                file,
                relative,
                bytes,
                reference,
            });
        }
        // Every file of a folder in the trash, not only the one a restore
        // takes: a service that synchronizes the archive can leave a copy
        // beside it.
        let Some(trash) = self.own.trash.dir() else {
            return Ok(found);
        };
        let (files, missed) = markdown_files(trash);
        // The identity a folder's documents carry, or else the name of the
        // folder, as the trash takes it. A file that cannot be read stops
        // neither.
        let mut ids: HashMap<PathBuf, String> = HashMap::new();
        for (relative, _, bytes) in &files {
            if let (Some(folder), Some(id)) = (trash_folder(relative), written_identity(bytes)) {
                ids.entry(folder).or_insert(id);
            }
        }
        let of_folder = |relative: &str| {
            trash_folder(relative).map(|folder| {
                ids.get(&folder)
                    .cloned()
                    .unwrap_or_else(|| folder.to_string_lossy().into_owned())
            })
        };
        for relative in missed {
            found.unreadable.push(unreadable(of_folder(&relative)));
        }
        for (relative, file, bytes) in files {
            let reference = written_identity(&bytes).or_else(|| of_folder(&relative));
            found.held.push(Held {
                place: "trash",
                relative: file.strip_prefix(root).map_or_else(|_| slash(&file), slash),
                file,
                bytes,
                reference,
            });
        }
        Ok(found)
    }

    fn find_to_erase(&mut self, text: &str) -> Result<Value> {
        self.own.scan()?;
        let found = self.found()?;
        let mut items = Vec::new();
        for held in &found.held {
            let cuts = cuts(&held.bytes, text.as_bytes());
            if cuts.is_empty() {
                continue;
            }
            let id = format!(
                "{}:{}:{}:{}",
                held.place,
                short(&held.bytes),
                format_cuts(&cuts),
                short(held.relative.as_bytes())
            );
            let mut item = json!({ "id": id, "in": held.place });
            if let Some(reference) = &held.reference {
                item["reference"] = json!(reference);
            }
            items.push(item);
        }
        let still_in = self.still_holding(text, &found)?;
        for kept in self.own.store.kept_holding(text)? {
            items.push(match kept {
                Kept::Replaced(doc, name) => {
                    json!({ "id": format!("replaced:{name}:{doc}"), "in": "replaced", "reference": doc })
                }
                Kept::Proposal(n, doc) => {
                    json!({ "id": format!("proposal:{n}"), "in": "proposal", "reference": doc })
                }
                Kept::Retry(name) => json!({ "id": format!("retry:{name}"), "in": "retry" }),
            });
        }
        let mut response = json!({ "items": items, "still_in": still_in });
        self.report_unreadable(None, &mut response);
        Ok(response)
    }

    /// What holds the text where Erase does not cut it: names, and the
    /// documents of the references. Before them, what could not be searched.
    fn still_holding(&mut self, text: &str, found: &Found) -> Result<Vec<Value>> {
        let holds = |value: &str| contains(value.as_bytes(), text.as_bytes());
        let mut still = found.unreadable.clone();
        let mut add = |entry: Value| {
            if !still.contains(&entry) {
                still.push(entry);
            }
        };
        let vocabulary = self.own.vocabulary_now()?;
        for doc in self.own.index.docs()? {
            let classification = self.own.classification(&doc, &vocabulary)?;
            let mut names = classification.values("topics");
            names.extend(classification.values("tags"));
            if holds(&doc.path) || names.iter().any(|name| holds(name)) {
                add(json!({ "in": "name", "reference": doc.id }));
            }
        }
        for held in found.held.iter().filter(|held| held.place == "trash") {
            if holds(&held.relative) {
                add(json!({ "in": "name", "reference": held.reference }));
            }
        }
        for doc in self.own.store.names_holding(text)? {
            add(match doc {
                Some(doc) => json!({ "in": "name", "reference": doc }),
                None => json!({ "in": "name" }),
            });
        }
        for (path, id) in self.own.store.formers()? {
            if holds(&path) {
                add(json!({ "in": "name", "reference": id }));
            }
        }
        let aliases = self.own.store.aliases()?;
        if aliases
            .iter()
            .any(|(topic, alias)| holds(topic) || holds(alias))
        {
            add(json!({ "in": "name" }));
        }
        self.references.open(None)?;
        for collection in self.collections().into_iter().skip(1) {
            let name = collection.record.as_deref().unwrap_or_default();
            for doc in collection.index.docs()? {
                let front = doc.front.as_deref().unwrap_or_default();
                if [&doc.path, &doc.title, &doc.body, front]
                    .iter()
                    .any(|value| holds(value))
                {
                    add(json!({ "in": "reference", "reference": qualified(name, &doc.id) }));
                }
            }
        }
        Ok(still)
    }

    fn erase_ids(&mut self, ids: &[String]) -> Result<Value> {
        self.own.scan()?;
        let held = self.found()?.held;
        let (mut erased, mut unknown) = (Vec::new(), Vec::new());
        for id in ids {
            if self.erase_one(id, &held)? {
                erased.push(id);
            } else {
                unknown.push(id);
            }
        }
        self.own.scan()?;
        self.own.index.finish_removals()?;
        self.own.store.finish_erasure()?;
        let mut response = json!({ "erased": erased, "unknown": unknown });
        // What was erased is reported whatever the pages do.
        if let Err(error) = self.update_pages() {
            response["browse"] = error.to_response();
        }
        Ok(response)
    }

    fn erase_one(&self, id: &str, held: &[Held]) -> Result<bool> {
        let Some((place, name)) = id.split_once(':') else {
            return Ok(false);
        };
        let kept = match place {
            "replaced" => match name.split_once(':') {
                Some((digest, doc)) => Kept::Replaced(doc.into(), digest.into()),
                None => return Ok(false),
            },
            "proposal" => match name.parse() {
                Ok(n) => Kept::Proposal(n, String::new()),
                Err(_) => return Ok(false),
            },
            "retry" => Kept::Retry(name.into()),
            "document" | "trash" => {
                let mut parts = name.splitn(3, ':');
                let (Some(version), Some(cuts), Some(path)) =
                    (parts.next(), parts.next(), parts.next())
                else {
                    return Ok(false);
                };
                let found = held.iter().find(|h| {
                    h.place == place
                        && short(h.relative.as_bytes()) == path
                        && short(&h.bytes) == version
                });
                let Some(found) = found else {
                    return Ok(false);
                };
                let Some(left) = cut(&found.bytes, cuts) else {
                    return Ok(false);
                };
                return exchange(&found.file, Some(&found.bytes), Some(&left));
            }
            _ => return Ok(false),
        };
        self.own.store.erase_kept(&kept)
    }
}
