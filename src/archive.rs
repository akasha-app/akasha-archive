use crate::browse::{self, Existing, Lists};
use crate::embedder::Embedder;
use crate::error::{ArchiveError, Result};
use crate::index::Doc;
use crate::paths::Paths;
use crate::records::Settings;
use crate::store::{Mark, PROPOSAL_PREFIX, PairState, Receipt};
use crate::text::{self, ID_FIELD, normalize, sha256_hex, written_identity};
use crate::time::{now_seconds, rfc3339};
use serde_json::{Map, Value, json};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

mod collection;
mod discovery;
mod proposals;
mod records;

use collection::*;
use records::*;

const DEFAULT_LIMIT: usize = 10;

/// Begins the request keys Archive makes for the steps of one request.
const OWN_KEY: char = '\u{1f}';

pub struct Archive {
    own: Collection,
    records: Records,
    embedder: Option<RefCell<Box<dyn Embedder>>>,
}

/// What a save will write, checked but not written.
struct Planned {
    content: String,
    topics: Vec<String>,
    tags: Vec<String>,
    related: Vec<String>,
    wanted: PathBuf,
}

struct Revision {
    /// None when the passage does not fit a document that changed.
    text: Option<String>,
    proposal: String,
}

struct Source {
    doc: Doc,
    current_version: String,
    version: Option<String>,
}

struct Request(Map<String, Value>);

impl Request {
    fn new(value: Value) -> Result<Self> {
        match value {
            Value::Object(map) => Ok(Self(map)),
            _ => Err(ArchiveError::malformed("the request must be a JSON object")),
        }
    }

    fn str(&self, key: &str) -> Result<Option<&str>> {
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => Ok(Some(s)),
            Some(_) => Err(ArchiveError::malformed(format!("{key} must be a string"))),
        }
    }

    fn required(&self, key: &str) -> Result<&str> {
        self.str(key)?
            .ok_or_else(|| ArchiveError::malformed(format!("{key} is required")))
    }

    fn strings(&self, key: &str) -> Result<Vec<String>> {
        strings(self.0.get(key), key)
    }

    fn requests(&self, key: &str) -> Result<Vec<Request>> {
        match self.0.get(key) {
            Some(Value::Array(items)) if !items.is_empty() => {
                items.iter().cloned().map(Self::new).collect()
            }
            _ => Err(ArchiveError::malformed(format!("{key} must list objects"))),
        }
    }

    fn date(&self, key: &str) -> Result<Option<&str>> {
        let value = self.str(key)?;
        if let Some(date) = value
            && !text::is_date(date)
        {
            return Err(ArchiveError::malformed(format!("{key} must be YYYY-MM-DD")));
        }
        Ok(value)
    }

    fn limit(&self) -> Result<Option<usize>> {
        match self.0.get("limit") {
            None | Some(Value::Null) => Ok(None),
            Some(v) => v
                .as_u64()
                .filter(|n| *n > 0)
                .map(|n| Some(n as usize))
                .ok_or_else(|| ArchiveError::malformed("limit must be a positive integer")),
        }
    }

    fn cursor(&self) -> Result<usize> {
        match self.str("cursor")? {
            None => Ok(0),
            Some(c) => c
                .parse()
                .map_err(|_| ArchiveError::malformed("cursor is not one this command returned")),
        }
    }
}

fn strings(value: Option<&Value>, key: &str) -> Result<Vec<String>> {
    match value {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| ArchiveError::malformed(format!("{key} must list strings")))
            })
            .collect(),
        Some(_) => Err(ArchiveError::malformed(format!("{key} must be a list"))),
    }
}

fn facet_name(value: &str) -> Result<&'static str> {
    match value {
        "topics" | "topic" => Ok("topics"),
        "tags" | "tag" => Ok("tags"),
        "date" => Ok("date"),
        "kind" => Ok("kind"),
        _ => Err(ArchiveError::malformed(
            "facet must be topics, tags, date or kind",
        )),
    }
}

fn document_name(request: &Request) -> Result<String> {
    let title = match request.str("title")? {
        Some(title) => title.to_string(),
        None => {
            let parsed = text::parse(request.required("text")?);
            text::field(parsed.front, "title")
                .or_else(|| text::title(parsed.body))
                .unwrap_or_else(|| "Untitled".into())
        }
    };
    Ok(format!("{}.md", text::file_name(&title)))
}

fn receipt_input(op: &str, request: &Request) -> String {
    json!({ "op": op, "request": Value::Object(request.0.clone()) }).to_string()
}

fn new_id() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)
        .map_err(|e| ArchiveError::Io(std::io::Error::other(e.to_string())))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn derived_id(path: &str) -> String {
    format!("p{}", &sha256_hex(path.as_bytes())[..24])
}

const PROTECTED_FIELDS: [&str; 5] = [ID_FIELD, "date", "kind", "topics", "tags"];

fn keep_metadata(current: &str, revised: &str) -> String {
    let existing = text::blocks(text::parse(current).front);
    let proposed = text::blocks(text::parse(revised).front);
    let mut kept: Vec<(&str, Option<String>)> = existing
        .iter()
        .filter(|(key, _)| {
            PROTECTED_FIELDS.contains(&key.as_str()) || !proposed.iter().any(|(k, _)| k == key)
        })
        .map(|(key, block)| (key.as_str(), Some(block.clone())))
        .collect();
    for key in PROTECTED_FIELDS {
        if !existing.iter().any(|(k, _)| k == key) {
            kept.push((key, None));
        }
    }
    text::with_blocks(revised, &kept)
}

fn relative_destination(value: &str) -> Result<PathBuf> {
    let invalid = || ArchiveError::InvalidDestination("it must stay inside the archive".into());
    let mut path = PathBuf::new();
    for component in Path::new(value).components() {
        match component {
            Component::Normal(part) => {
                let part_text = part.to_string_lossy();
                if part_text.starts_with('.') {
                    return Err(ArchiveError::InvalidDestination(
                        "hidden folders hold Archive's own data".into(),
                    ));
                }
                if part_text.contains('\\') {
                    return Err(invalid());
                }
                path.push(part);
            }
            Component::CurDir => {}
            _ => return Err(invalid()),
        }
    }
    if path.as_os_str().is_empty() {
        return Err(invalid());
    }
    Ok(path)
}

fn diary_folder(date: &str) -> PathBuf {
    PathBuf::from("Diary").join(&date[..4]).join(&date[5..7])
}

fn topic_folder(topic: &str) -> PathBuf {
    PathBuf::from("Topics").join(text::file_name(topic))
}

fn markdown_file(path: &Path) -> Result<()> {
    let is_markdown = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"));
    if is_markdown {
        Ok(())
    } else {
        Err(ArchiveError::InvalidDestination(
            "Archive keeps Markdown files ending in .md".into(),
        ))
    }
}

fn free_path(root: &Path, wanted: &Path) -> PathBuf {
    let mut relative = wanted.to_path_buf();
    let mut n = 2;
    while root.join(&relative).exists() {
        relative = with_stem_suffix(wanted, n);
        n += 1;
    }
    relative
}

pub(crate) fn inside_archive(root: &Path, relative: &Path) -> Result<()> {
    let mut walked = root.to_path_buf();
    for part in relative.parent().into_iter().flat_map(Path::components) {
        walked.push(part);
        if std::fs::symlink_metadata(&walked).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(ArchiveError::InvalidDestination(
                "a folder on the way is a link that may leave the archive".into(),
            ));
        }
    }
    Ok(())
}

fn slash(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn stage(path: &Path, bytes: &[u8]) -> Result<PathBuf> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let temp = dir.join(format!(".akasha-write-{}", new_id()?));
    std::fs::write(&temp, bytes)?;
    Ok(temp)
}

fn restore(backup: &Path, path: &Path) {
    if std::fs::hard_link(backup, path).is_ok() {
        let _ = std::fs::remove_file(backup);
    } else if !path.exists() {
        let _ = std::fs::rename(backup, path);
    }
}

fn commit_staged(temp: &Path, path: &Path) -> Result<()> {
    if let Err(e) = std::fs::rename(temp, path) {
        let _ = std::fs::remove_file(temp);
        return Err(e.into());
    }
    Ok(())
}

fn write_atomically(path: &Path, bytes: &[u8]) -> Result<()> {
    let temp = stage(path, bytes)?;
    commit_staged(&temp, path)
}

/// Puts `new` in the place of a file last seen with the content `seen`, or
/// takes the file away when there is nothing new. False when someone wrote
/// there in the meantime; what they wrote then stays.
fn exchange(path: &Path, seen: Option<&[u8]>, new: Option<&[u8]>) -> Result<bool> {
    let staged = new.map(|bytes| stage(path, bytes)).transpose()?;
    let exchanged = exchange_staged(path, seen, staged.as_deref());
    if let Some(staged) = staged {
        let _ = std::fs::remove_file(staged);
    }
    exchanged
}

fn exchange_staged(path: &Path, seen: Option<&[u8]>, staged: Option<&Path>) -> Result<bool> {
    let backup = match seen {
        Some(seen) => {
            let backup = path.with_file_name(format!(".akasha-replaced-{}", new_id()?));
            std::fs::rename(path, &backup)?;
            if std::fs::read(&backup).ok().as_deref() != Some(seen) {
                restore(&backup, path);
                return Ok(false);
            }
            Some(backup)
        }
        None => None,
    };
    // A link, unlike a rename, never replaces a file that appeared here.
    let placed = staged.map_or(Ok(()), |staged| std::fs::hard_link(staged, path));
    if let Err(error) = &placed
        && error.kind() != std::io::ErrorKind::AlreadyExists
        && let Some(backup) = &backup
    {
        restore(backup, path);
    } else if let Some(backup) = &backup {
        let _ = std::fs::remove_file(backup);
    }
    match placed {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn with_stem_suffix(path: &Path, n: usize) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let name = match path.extension() {
        Some(ext) => format!("{stem} {n}.{}", ext.to_string_lossy()),
        None => format!("{stem} {n}"),
    };
    path.with_file_name(name)
}

impl Archive {
    pub fn open(paths: Paths) -> Result<Self> {
        #[cfg(feature = "local-search")]
        let embedder = crate::local_model::LocalModel::installed(&paths)
            .map(|model| Box::new(model) as Box<dyn Embedder>);
        #[cfg(not(feature = "local-search"))]
        let embedder = None;
        Self::open_with(paths, embedder)
    }

    pub fn open_with(paths: Paths, embedder: Option<Box<dyn Embedder>>) -> Result<Self> {
        // First, because an archive that may only be read can turn out to be
        // the one to open for writing.
        let settings = Settings::read(&paths)?;
        let records = Records::new(settings, &paths)?;
        Ok(Self {
            own: Collection::open(paths)?,
            records,
            embedder: embedder.map(RefCell::new),
        })
    }

    pub fn handle(&mut self, op: &str, request: Value) -> Value {
        match self.dispatch(op, request) {
            Ok(response) => response,
            Err(error) => error.to_response(),
        }
    }

    fn dispatch(&mut self, op: &str, request: Value) -> Result<Value> {
        let request = Request::new(request)?;
        if request
            .0
            .get("key")
            .and_then(Value::as_str)
            .is_some_and(|key| key.starts_with(OWN_KEY))
        {
            return Err(ArchiveError::malformed(
                "key must not start with a control character",
            ));
        }
        let only_reads = matches!(
            op,
            "read" | "search" | "similar" | "related" | "vocabulary" | "embed" | "status"
        );
        if !only_reads {
            self.records.refuse_foreign(&request)?;
        }
        match op {
            "save" => self.save_once(request),
            "revise" => self.with_receipt(op, request, Self::revise),
            "classify" => self.with_receipt(op, request, Self::classify),
            "suggest" => self.with_receipt(op, request, Self::suggest),
            "decide" => self.with_receipt(op, request, Self::decide),
            "move" => self.with_receipt(op, request, Self::relocate),
            "repair" => self.with_receipt(op, request, Self::repair),
            "propose" => self.propose(&request),
            "remove" => self.with_receipt(op, request, Self::remove),
            "merge" => self.with_receipt(op, request, Self::merge),
            "split" => {
                let key = request.required("key")?.to_string();
                self.with_receipt(op, request, |archive, request| archive.split(request, &key))
            }
            "restore" => self.with_receipt(op, request, Self::restore),
            "purge" => self.with_receipt(op, request, Self::purge),
            "trash" => self.trash(),
            "read" => self.read(&request),
            "search" => self.search(&request),
            "similar" => self.similar(&request),
            "related" => self.related(&request),
            "vocabulary" => self.vocabulary(&request),
            "refresh" => self.refresh(),
            "embed" => self.embed(&request),
            "browse" => {
                self.own.scan()?;
                self.write_pages()
            }
            "status" => self.status(&request),
            _ => Err(ArchiveError::malformed(format!("unknown operation {op}"))),
        }
    }

    fn with_receipt(
        &mut self,
        op: &str,
        mut request: Request,
        run: impl FnOnce(&mut Self, &Request) -> Result<Value>,
    ) -> Result<Value> {
        let key = match request.0.remove("key") {
            None | Some(Value::Null) => return run(self, &request),
            Some(Value::String(key)) => key,
            Some(_) => return Err(ArchiveError::malformed("key must be a string")),
        };
        let input = receipt_input(op, &request);
        if let Some(response) = self.repeated(&key, &input)? {
            return Ok(response);
        }
        if self.own.store.started_save(&key)?.is_some() {
            return Err(ArchiveError::KeyReused);
        }
        let response = run(self, &request)?;
        self.own
            .store
            .keep_receipt(&key, &input, &response, now_seconds())?;
        Ok(response)
    }

    fn save_once(&mut self, mut request: Request) -> Result<Value> {
        let key = request.required("key")?.to_string();
        request.0.remove("key");
        let input = receipt_input("save", &request);
        if let Some(response) = self.repeated(&key, &input)? {
            return Ok(response);
        }
        let (id, written) = match self.own.store.started_save(&key)? {
            Some((started, _)) if started != input => return Err(ArchiveError::KeyReused),
            Some((_, id)) => {
                let written = self.interrupted_save(&id)?;
                (id, written)
            }
            None => {
                let id = new_id()?;
                self.own
                    .store
                    .start_save(&key, &input, &id, now_seconds())?;
                (id, None)
            }
        };
        let response = match written {
            Some(response) => response,
            None => match self.save(&request, &id) {
                Ok(response) => response,
                Err(error) => {
                    self.own.store.finish_save(&key)?;
                    return Err(error);
                }
            },
        };
        self.own
            .store
            .keep_receipt(&key, &input, &response, now_seconds())?;
        self.own.store.finish_save(&key)?;
        Ok(response)
    }

    fn interrupted_save(&mut self, id: &str) -> Result<Option<Value>> {
        let scan = self.own.scan()?;
        let Some(doc) = self.own.index.doc(id)? else {
            if self.own.store.is_retired(id)? {
                return Err(ArchiveError::Removed);
            }
            if !scan.unreadable.is_empty() {
                return Err(ArchiveError::Unreadable);
            }
            return Ok(None);
        };
        let bytes = self.own.current_bytes(&doc)?;
        Ok(Some(self.saved(id, &doc.path, &bytes, true)))
    }

    fn repeated(&mut self, key: &str, input: &str) -> Result<Option<Value>> {
        match self.own.store.receipt(key, input)? {
            Receipt::New => Ok(None),
            Receipt::Reused => Err(ArchiveError::KeyReused),
            Receipt::Repeat(mut response) => {
                response["repeat"] = json!(true);
                if response.get("remaining").is_some() {
                    self.own.scan()?;
                    if let Some(id) = response["reference"].as_str().map(str::to_string)
                        && self.own.index.doc(&id)?.is_some()
                    {
                        response.as_object_mut().map(|r| r.remove("remaining"));
                        response["unresolved_links"] = json!(self.own.unresolved(&id)?);
                        self.own
                            .store
                            .keep_receipt(key, input, &response, now_seconds())?;
                    }
                }
                if let Some(id) = response["reference"].as_str()
                    && let Some(doc) = self.own.index.doc(id)?
                {
                    response["relative_path"] = json!(doc.path);
                    response["path"] = json!(self.own.absolute(&doc.path));
                }
                Ok(Some(response))
            }
        }
    }

    fn finish_indexing(&self, id: &str, path: &str, bytes: &[u8], response: &mut Value) {
        match self
            .own
            .put(id, path, bytes)
            .and_then(|()| self.own.unresolved(id))
        {
            Ok(unresolved) => response["unresolved_links"] = json!(unresolved),
            Err(error) => {
                response["remaining"] = json!([{ "step": "index", "code": error.code() }]);
            }
        }
    }

    fn intended_topics(&self, hints: Vec<String>) -> Result<Vec<String>> {
        let vocabulary = self.own.vocabulary_now()?;
        let mut topics: Vec<String> = Vec::new();
        for hint in hints {
            let topic = vocabulary
                .topic_of_alias(&hint)
                .map(str::to_string)
                .unwrap_or(hint);
            if !topics.iter().any(|t| normalize(t) == normalize(&topic)) {
                topics.push(topic);
            }
        }
        Ok(topics)
    }

    fn planned(&self, request: &Request, id: &str) -> Result<Planned> {
        let source = request.required("text")?;
        let date = request.date("date")?;
        let kind = request.str("kind")?;
        let topics = self.intended_topics(request.strings("topics")?)?;
        let tags = request.strings("tags")?;
        let related = request.strings("related")?;
        let hints: Vec<(&str, Option<&str>)> =
            [(ID_FIELD, Some(id)), ("date", date), ("kind", kind)]
                .into_iter()
                .filter(|(_, value)| value.is_some())
                .collect();
        let content = text::with_fields(source, &hints);
        let name = document_name(request)?;
        let wanted = match request.str("destination")? {
            Some(destination) => {
                let path = relative_destination(destination)?;
                if destination.ends_with('/') {
                    path.join(&name)
                } else {
                    markdown_file(&path)?;
                    path
                }
            }
            None => match (date, kind) {
                (Some(date), Some("diary")) => diary_folder(date).join(format!("{date} {name}")),
                _ if topics.len() == 1 => topic_folder(&topics[0]).join(&name),
                _ => PathBuf::from("Inbox").join(&name),
            },
        };
        inside_archive(self.own.paths.archive_dir(), &wanted)?;
        Ok(Planned {
            content,
            topics,
            tags,
            related,
            wanted,
        })
    }

    fn saved(&self, id: &str, path: &str, bytes: &[u8], repeat: bool) -> Value {
        let mut response = json!({
            "reference": id,
            "path": self.own.absolute(path),
            "relative_path": path,
            "version": sha256_hex(bytes),
            "unresolved_links": [],
            "repeat": repeat,
        });
        self.finish_indexing(id, path, bytes, &mut response);
        response
    }

    fn save(&mut self, request: &Request, id: &str) -> Result<Value> {
        let Planned {
            content,
            topics,
            tags,
            related,
            wanted,
        } = self.planned(request, id)?;
        let root = self.own.paths.archive_dir().to_path_buf();
        let relative = slash(&free_path(&root, &wanted));
        let bytes = content.into_bytes();
        for topic in &topics {
            self.own.store.mark(id, "topics", topic, Mark::Caller)?;
        }
        for tag in &tags {
            self.own.store.mark(id, "tags", tag, Mark::Caller)?;
        }
        for other in &related {
            let other = self.own.followed(other)?;
            if self.own.store.pair(id, &other)?.is_none() {
                self.own
                    .store
                    .set_pair(id, &other, Some(PairState::Suggested))?;
            }
        }
        write_atomically(&root.join(&relative), &bytes)?;
        Ok(self.saved(id, &relative, &bytes, false))
    }

    fn read(&mut self, request: &Request) -> Result<Value> {
        let (record, request) = self.only(request)?;
        let collection = self.collection(record.as_deref())?;
        if let Some(reference) = request.str("reference")?
            && reference.starts_with(PROPOSAL_PREFIX)
        {
            let (document, text) = collection
                .store
                .proposal(reference)?
                .ok_or(ArchiveError::UnknownReference)?;
            return Ok(json!({ "reference": reference, "document": document, "text": text }));
        }
        let mut response = collection.read(&request)?;
        if record.is_some() {
            self.report_unreadable(record.as_deref(), &mut response);
        }
        Ok(response)
    }

    fn related(&mut self, request: &Request) -> Result<Value> {
        let (record, request) = self.only(request)?;
        let mut response = self.collection(record.as_deref())?.related(&request)?;
        if record.is_some() {
            self.report_unreadable(record.as_deref(), &mut response);
        }
        Ok(response)
    }

    fn vocabulary(&mut self, request: &Request) -> Result<Value> {
        let prefix = normalize(request.str("prefix")?.unwrap_or(""));
        let record = request.str("record")?;
        self.read_records(record)?;
        let (mut topics, mut tags) = (Vec::new(), Vec::new());
        for collection in self.collections(record)? {
            let (more_topics, more_tags) = collection.names(&prefix)?;
            topics.extend(more_topics);
            tags.extend(more_tags);
        }
        let mut response = json!({ "topics": topics, "tags": tags });
        self.report_unreadable(record, &mut response);
        Ok(response)
    }

    fn revision(&self, request: &Request, current: &[u8], fresh: bool) -> Result<Revision> {
        let current = String::from_utf8_lossy(current);
        let (revised, passage) = match (request.str("text")?, request.0.get("passage")) {
            (Some(new_text), None) => (Some(new_text.to_string()), &Value::Null),
            (None, Some(passage)) => {
                let wanted = Request::new(passage.clone())?;
                let old = wanted.required("old")?;
                let new = wanted.required("new")?;
                if old.is_empty() {
                    return Err(ArchiveError::malformed("passage.old must not be empty"));
                }
                let revised = match current.matches(old).count() {
                    0 if fresh => return Err(ArchiveError::PassageMissing),
                    1 => Some(current.replacen(old, new, 1)),
                    n if n > 1 && fresh => return Err(ArchiveError::PassageNotUnique),
                    _ => None,
                };
                (revised, passage)
            }
            _ => return Err(ArchiveError::malformed("give either text or passage")),
        };
        let text = revised.map(|revised| keep_metadata(&current, &revised));
        Ok(Revision {
            proposal: text.clone().unwrap_or_else(|| passage.to_string()),
            text,
        })
    }

    fn revise(&mut self, request: &Request) -> Result<Value> {
        let doc = self.own.resolve(request)?;
        let version = request.required("version")?;
        let current = self.own.current_bytes(&doc)?;
        let fresh = sha256_hex(&current) == version;
        let Revision { text, proposal } = self.revision(request, &current, fresh)?;
        let revised = match text {
            Some(revised) if fresh => revised,
            _ => {
                let proposal = self
                    .own
                    .store
                    .keep_proposal(&doc.id, &proposal, now_seconds())?;
                return Ok(json!({
                    "outcome": "stale",
                    "reference": doc.id,
                    "current_version": sha256_hex(&current),
                    "proposal": proposal,
                }));
            }
        };
        self.replace(&doc, &current, revised.into_bytes(), &proposal)
    }

    /// Replaces the text of a document that was `current` a moment ago.
    /// When that cannot be done safely, keeps `proposal` instead.
    fn replace(
        &mut self,
        doc: &Doc,
        current: &[u8],
        bytes: Vec<u8>,
        proposal: &str,
    ) -> Result<Value> {
        let now = now_seconds();
        let path = self.own.paths.archive_dir().join(&doc.path);
        let staged = stage(&path, &bytes)?;
        let kept_separately = |archive: &Self| -> Result<Value> {
            let _ = std::fs::remove_file(&staged);
            let proposal = archive.own.store.keep_proposal(&doc.id, proposal, now)?;
            Ok(json!({
                "outcome": "kept_separately",
                "reference": doc.id,
                "proposal": proposal,
            }))
        };
        let backup = path.with_file_name(format!(".akasha-replaced-{}", new_id()?));
        if std::fs::rename(&path, &backup).is_err() {
            return kept_separately(self);
        }
        let replaced = std::fs::read(&backup).unwrap_or_default();
        if replaced != current {
            restore(&backup, &path);
            return kept_separately(self);
        }
        if let Err(error) = self.own.store.keep_replaced(&doc.id, &replaced) {
            restore(&backup, &path);
            let _ = std::fs::remove_file(&staged);
            return Err(error);
        }
        // A link, unlike a rename, fails when another program created the
        // file again after the old one was moved aside, so its write stands.
        // No rename fallback when the link fails for another reason: a
        // rename would overwrite a write made in that instant.
        if let Err(error) = std::fs::hard_link(&staged, &path) {
            let taken = error.kind() == std::io::ErrorKind::AlreadyExists || path.exists();
            if taken {
                let _ = std::fs::remove_file(&backup);
            } else {
                restore(&backup, &path);
            }
            return kept_separately(self);
        }
        let _ = std::fs::remove_file(&staged);
        let _ = std::fs::remove_file(&backup);
        let mut response = json!({
            "outcome": "applied",
            "reference": doc.id,
            "path": self.own.absolute(&doc.path),
            "relative_path": doc.path,
            "version": sha256_hex(&bytes),
            "unresolved_links": [],
            "repeat": false,
        });
        self.finish_indexing(&doc.id, &doc.path, &bytes, &mut response);
        Ok(response)
    }

    fn classify(&mut self, request: &Request) -> Result<Value> {
        let doc = self.own.resolve(request)?;
        if let Some(set) = request.0.get("set") {
            let set = Request::new(set.clone())?;
            if let Some(date) = set.date("date")? {
                self.own.store.mark(&doc.id, "date", date, Mark::Explicit)?;
            }
            if let Some(kind) = set.str("kind")? {
                self.own.store.mark(&doc.id, "kind", kind, Mark::Explicit)?;
            }
            for facet in ["topics", "tags"] {
                for value in set.strings(facet)? {
                    self.own
                        .store
                        .unmark(&doc.id, facet, Some(&value), Mark::Rejected)?;
                    self.own
                        .store
                        .mark(&doc.id, facet, &value, Mark::Explicit)?;
                }
            }
        }
        if let Some(clear) = request.0.get("clear") {
            let clear = Request::new(clear.clone())?;
            for facet in ["date", "kind"] {
                if clear.0.get(facet).and_then(Value::as_bool).unwrap_or(false) {
                    self.own
                        .store
                        .unmark(&doc.id, facet, None, Mark::Explicit)?;
                }
            }
            for facet in ["topics", "tags"] {
                for value in clear.strings(facet)? {
                    self.own
                        .store
                        .unmark(&doc.id, facet, Some(&value), Mark::Explicit)?;
                    self.own
                        .store
                        .unmark(&doc.id, facet, Some(&value), Mark::Caller)?;
                }
            }
        }
        let vocabulary = self.own.vocabulary_now()?;
        Ok(json!({
            "reference": doc.id,
            "classification": self.own.classification(&doc, &vocabulary)?.to_json(),
        }))
    }

    fn suggest(&mut self, request: &Request) -> Result<Value> {
        let mut suggestions = Vec::new();
        if let Some(alias) = request.0.get("alias") {
            let alias = Request::new(alias.clone())?;
            let body = json!({
                "alias": { "topic": alias.required("topic")?, "alias": alias.required("alias")? }
            });
            suggestions
                .push(json!({ "id": self.own.store.add_suggestion(&body)?, "suggestion": body }));
        }
        if request.str("reference")?.is_some() || request.str("path")?.is_some() {
            let doc = self.own.resolve(request)?;
            for facet in ["topics", "tags"] {
                for value in request.strings(facet)? {
                    self.own.store.mark(&doc.id, facet, &value, Mark::Caller)?;
                    let body = json!({ "reference": doc.id, "facet": facet, "value": value });
                    suggestions.push(
                        json!({ "id": self.own.store.add_suggestion(&body)?, "suggestion": body }),
                    );
                }
            }
            for other in request.strings("related")? {
                let other = self.own.doc_by_id(&other)?.id;
                if self.own.store.pair(&doc.id, &other)?.is_none() {
                    self.own
                        .store
                        .set_pair(&doc.id, &other, Some(PairState::Suggested))?;
                }
                let body = json!({ "pair": [doc.id, other] });
                suggestions.push(
                    json!({ "id": self.own.store.add_suggestion(&body)?, "suggestion": body }),
                );
            }
        }
        if suggestions.is_empty() {
            return Err(ArchiveError::malformed(
                "suggest needs an alias, or a reference with topics, tags or related",
            ));
        }
        Ok(json!({ "suggestions": suggestions }))
    }

    fn decide(&mut self, request: &Request) -> Result<Value> {
        let verdict = request.required("verdict")?;
        if !matches!(verdict, "confirm" | "reject" | "undo") {
            return Err(ArchiveError::malformed(
                "verdict must be confirm, reject or undo",
            ));
        }
        if let Some(id) = request.str("suggestion")? {
            let body = self
                .own
                .store
                .suggestion(id)?
                .ok_or_else(|| ArchiveError::malformed("unknown suggestion"))?;
            let mut target = Request::new(body)?;
            target.0.insert("verdict".into(), json!(verdict));
            let response = self.decide(&target)?;
            self.own.store.settle_suggestion(id, verdict)?;
            return Ok(response);
        }
        if let Some(alias) = request.0.get("alias") {
            let alias = Request::new(alias.clone())?;
            let (topic, name) = (alias.required("topic")?, alias.required("alias")?);
            match verdict {
                "confirm" => self.own.store.add_alias(topic, name)?,
                _ => self.own.store.remove_alias(topic, name)?,
            }
            return Ok(json!({ "decided": verdict }));
        }
        if let Some(pair) = request.0.get("pair") {
            let pair = strings(Some(pair), "pair")?;
            let [a, b] = pair.as_slice() else {
                return Err(ArchiveError::malformed("pair must name two references"));
            };
            let (a, b) = (&self.own.doc_by_id(a)?.id, &self.own.doc_by_id(b)?.id);
            if a == b {
                return Err(ArchiveError::malformed("pair must name two documents"));
            }
            let state = match verdict {
                "confirm" => Some(PairState::Confirmed),
                "reject" => Some(PairState::Rejected),
                _ => None,
            };
            self.own.store.set_pair(a, b, state)?;
            return Ok(json!({ "decided": verdict, "pair": [a, b] }));
        }
        if let Some(copy) = request.str("copy")? {
            return self.decide_copy(request.required("original")?, copy, verdict);
        }
        if let Some(response) = self.decide_proposal(request, verdict)? {
            return Ok(response);
        }
        let doc = self.own.resolve(request)?;
        let facet = facet_name(request.required("facet")?)?;
        let value = request.required("value")?;
        match verdict {
            "confirm" => {
                self.own
                    .store
                    .unmark(&doc.id, facet, Some(value), Mark::Rejected)?;
                self.own.store.mark(&doc.id, facet, value, Mark::Explicit)?;
            }
            "reject" => {
                self.own
                    .store
                    .unmark(&doc.id, facet, Some(value), Mark::Explicit)?;
                self.own.store.mark(&doc.id, facet, value, Mark::Rejected)?;
            }
            _ => {
                self.own
                    .store
                    .unmark(&doc.id, facet, Some(value), Mark::Explicit)?;
                self.own
                    .store
                    .unmark(&doc.id, facet, Some(value), Mark::Rejected)?;
            }
        }
        let vocabulary = self.own.vocabulary_now()?;
        Ok(json!({
            "decided": verdict,
            "reference": doc.id,
            "classification": self.own.classification(&doc, &vocabulary)?.to_json(),
        }))
    }

    fn decide_copy(&mut self, original: &str, copy: &str, verdict: &str) -> Result<Value> {
        let copy = slash(&relative_destination(copy)?);
        if self.own.index.ambiguous_at(&copy)?.as_deref() != Some(original) {
            return Err(ArchiveError::malformed(
                "the copy is not reported as carrying that identity",
            ));
        }
        if verdict != "confirm" {
            return Err(ArchiveError::malformed(
                "a reported copy can only be confirmed as a separate document",
            ));
        }
        let path = self.own.paths.archive_dir().join(&copy);
        let current = std::fs::read(&path)?;
        let id = new_id()?;
        let bytes = text::with_fields(&String::from_utf8_lossy(&current), &[(ID_FIELD, Some(&id))])
            .into_bytes();
        write_atomically(&path, &bytes)?;
        self.own.put(&id, &copy, &bytes)?;
        self.own.index.clear_ambiguous(&copy)?;
        Ok(json!({
            "decided": verdict,
            "reference": id,
            "relative_path": copy,
            "version": sha256_hex(&bytes),
        }))
    }

    fn relocate(&mut self, request: &Request) -> Result<Value> {
        let doc = self.own.resolve(request)?;
        let destination = request.required("destination")?;
        let mut target = relative_destination(destination)?;
        if destination.ends_with('/') {
            target.push(Path::new(&doc.path).file_name().unwrap_or_default());
        }
        markdown_file(&target)?;
        inside_archive(self.own.paths.archive_dir(), &target)?;
        let target = slash(&target);
        let root = self.own.paths.archive_dir().to_path_buf();
        if target != doc.path && root.join(&target).exists() {
            return Err(ArchiveError::InvalidDestination(
                "a file already exists there".into(),
            ));
        }
        let current = self.own.current_bytes(&doc)?;
        let current_version = sha256_hex(&current);
        let affected = self.own.affected_links(&doc)?;
        let Some(version) = request.str("version")? else {
            return Ok(json!({
                "moved": false,
                "reference": doc.id,
                "relative_path": doc.path,
                "destination": target,
                "version": current_version,
                "affected_links": affected,
            }));
        };
        if version != current_version {
            return Ok(json!({
                "moved": false,
                "outcome": "stale",
                "reference": doc.id,
                "relative_path": doc.path,
                "current_version": current_version,
            }));
        }
        if target != doc.path {
            let to = root.join(&target);
            std::fs::create_dir_all(to.parent().unwrap_or(&root))?;
            if to.exists() {
                return Err(ArchiveError::InvalidDestination(
                    "a file already exists there".into(),
                ));
            }
            std::fs::rename(root.join(&doc.path), &to)?;
            if written_identity(&current).is_none() {
                self.own.store.set_path_id(&target, &doc.id)?;
            }
            self.own.put(&doc.id, &target, &current)?;
        }
        Ok(json!({
            "moved": true,
            "outcome": "applied",
            "reference": doc.id,
            "path": self.own.absolute(&target),
            "relative_path": target,
            "version": current_version,
            "affected_links": affected,
        }))
    }

    /// The document a request wants out of the way. A reference that now
    /// leads to the document holding the merged text must not take that one.
    fn leaving(&mut self, request: &Request) -> Result<Doc> {
        let doc = self.own.resolve(request)?;
        if let Some(reference) = request.str("reference")?
            && reference != doc.id
        {
            return Err(if self.own.trash.holds(reference) {
                ArchiveError::Trashed
            } else {
                ArchiveError::Removed
            });
        }
        // At the next scan a copy would take over the reference, as if the
        // document had come back by itself.
        if self.own.index.has_copies(&doc.id)? || self.own.trash.holds(&doc.id) {
            return Err(ArchiveError::AmbiguousCopy);
        }
        Ok(doc)
    }

    /// None when the file changed after the caller's version was checked;
    /// it then stays where it was.
    fn set_aside(&self, doc: &Doc, version: &str, into: Option<&str>) -> Result<Option<PathBuf>> {
        let from = self.own.paths.archive_dir().join(&doc.path);
        let file = self.own.trash.take(&doc.id, &doc.path, &from)?;
        // Only the moved file is safe from another write by path.
        if let Some(moved) = self.own.trash.find(&doc.id)?
            && sha256_hex(&moved.bytes) != version
        {
            self.own.trash.put_back(&moved, &from)?;
            return Ok(None);
        }
        self.own.store.discard(&doc.id, into)?;
        self.own.index.remove(&doc.id)?;
        Ok(Some(file))
    }

    fn remove(&mut self, request: &Request) -> Result<Value> {
        self.own.scan()?;
        let doc = self.leaving(request)?;
        let current_version = sha256_hex(&self.own.current_bytes(&doc)?);
        let affected = self.own.affected_links(&doc)?;
        let Some(version) = request.str("version")? else {
            return Ok(json!({
                "removed": false,
                "reference": doc.id,
                "relative_path": doc.path,
                "version": current_version,
                "affected_links": affected,
            }));
        };
        let file = if version == current_version {
            self.set_aside(&doc, version, None)?
        } else {
            None
        };
        let Some(file) = file else {
            return Ok(json!({
                "removed": false,
                "outcome": "stale",
                "reference": doc.id,
                "relative_path": doc.path,
                "current_version": sha256_hex(&self.own.current_bytes(&doc)?),
            }));
        };
        Ok(json!({
            "removed": true,
            "outcome": "applied",
            "reference": doc.id,
            "path": file.to_string_lossy(),
            "relative_path": doc.path,
            "version": current_version,
            "affected_links": affected,
        }))
    }

    fn sources(&mut self, request: &Request, target: &Doc) -> Result<Vec<Source>> {
        let mut sources: Vec<Source> = Vec::new();
        for entry in request.requests("sources")? {
            let doc = self.leaving(&entry)?;
            if doc.id == target.id || sources.iter().any(|s| s.doc.id == doc.id) {
                return Err(ArchiveError::malformed(
                    "sources must name each document once and not the one that remains",
                ));
            }
            let current_version = sha256_hex(&self.own.current_bytes(&doc)?);
            sources.push(Source {
                doc,
                current_version,
                version: entry.str("version")?.map(str::to_string),
            });
        }
        Ok(sources)
    }

    fn merge(&mut self, request: &Request) -> Result<Value> {
        self.own.scan()?;
        let target = self.own.resolve(request)?;
        let sources = self.sources(request, &target)?;
        let current = self.own.current_bytes(&target)?;
        let current_version = sha256_hex(&current);
        let Some(version) = request.str("version")? else {
            let sources = sources
                .iter()
                .map(|s| {
                    Ok(json!({
                        "reference": s.doc.id,
                        "relative_path": s.doc.path,
                        "version": s.current_version,
                        "affected_links": self.own.affected_links(&s.doc)?,
                    }))
                })
                .collect::<Result<Vec<_>>>()?;
            return Ok(json!({
                "merged": false,
                "reference": target.id,
                "relative_path": target.path,
                "version": current_version,
                "sources": sources,
            }));
        };
        if sources.iter().any(|s| s.version.is_none()) {
            return Err(ArchiveError::malformed("every source needs a version"));
        }
        let fresh = version == current_version;
        let rewritten = request.str("text")?.is_some() || request.0.contains_key("passage");
        let revision = if rewritten {
            Some(self.revision(request, &current, fresh)?)
        } else {
            None
        };
        if !fresh
            || sources
                .iter()
                .any(|s| s.version.as_ref() != Some(&s.current_version))
        {
            let mut response = json!({
                "merged": false,
                "outcome": "stale",
                "reference": target.id,
                "current_version": current_version,
                "sources": sources
                    .iter()
                    .map(|s| json!({
                        "reference": s.doc.id,
                        "relative_path": s.doc.path,
                        "current_version": s.current_version,
                    }))
                    .collect::<Vec<_>>(),
            });
            if let Some(revision) = revision {
                response["proposal"] = json!(self.own.store.keep_proposal(
                    &target.id,
                    &revision.proposal,
                    now_seconds()
                )?);
            }
            return Ok(response);
        }
        // The remaining document first, so that no text is ever only in the
        // trash if the merge is interrupted.
        let mut response = if rewritten {
            self.revise(request)?
        } else {
            json!({
                "outcome": "applied",
                "reference": target.id,
                "path": self.own.absolute(&target.path),
                "relative_path": target.path,
                "version": current_version,
                "unresolved_links": [],
                "repeat": false,
            })
        };
        if response["outcome"] != "applied" {
            response["merged"] = json!(false);
            return Ok(response);
        }
        let mut merged = Vec::new();
        for source in &sources {
            let mut entry = json!({
                "reference": source.doc.id,
                "relative_path": source.doc.path,
                "affected_links": self.own.affected_links(&source.doc)?,
            });
            // Reported rather than returned: the text is already in place,
            // and an error would hide that from the caller.
            let moved = self
                .carry_over(&source.doc, &target.id, &sources)
                .and_then(|()| {
                    self.set_aside(&source.doc, &source.current_version, Some(&target.id))
                });
            entry["trashed"] = json!(matches!(moved, Ok(Some(_))));
            match moved {
                Ok(Some(_)) => {}
                Ok(None) => entry["code"] = json!("stale"),
                Err(error) => entry["code"] = json!(error.code()),
            }
            merged.push(entry);
        }
        response["merged"] = json!(true);
        response["sources"] = json!(merged);
        if response.get("remaining").is_none() {
            response["unresolved_links"] = json!(self.own.unresolved(&target.id)?);
        }
        Ok(response)
    }

    /// Everything arrives as a suggestion, even what was decided for the
    /// source: nobody has decided it for the document that remains.
    fn carry_over(&self, from: &Doc, to: &str, sources: &[Source]) -> Result<()> {
        let vocabulary = self.own.vocabulary_now()?;
        let classification = self.own.classification(from, &vocabulary)?;
        for facet in ["topics", "tags"] {
            for value in classification.values(facet) {
                self.own.store.mark(to, facet, &value, Mark::Caller)?;
            }
        }
        for (other, state) in self.own.store.pairs_of(&from.id)? {
            let other = self.own.followed(&other)?;
            if state != PairState::Rejected
                && other != to
                && sources.iter().all(|s| s.doc.id != other)
                && self.own.store.pair(to, &other)?.is_none()
            {
                self.own
                    .store
                    .set_pair(to, &other, Some(PairState::Suggested))?;
            }
        }
        Ok(())
    }

    fn split(&mut self, request: &Request, key: &str) -> Result<Value> {
        let doc = self.own.resolve(request)?;
        let version = request.required("version")?;
        let mut revision = Request(request.0.clone());
        revision.0.remove("parts");
        let wanted = request.requests("parts")?;
        let keyed = |name: &str| format!("{OWN_KEY}split:{key}:{name}");
        // What a part inherits is settled once: shortening the original can
        // change it, and a repeat must save the same parts again.
        let input = receipt_input("split", request);
        let settled = match self.own.store.receipt(&keyed("parts"), &input)? {
            Receipt::Repeat(parts) => Some(parts),
            Receipt::New | Receipt::Reused => None,
        };
        let parts = match &settled {
            Some(parts) => {
                Request(Map::from_iter([("parts".into(), parts.clone())])).requests("parts")?
            }
            None => wanted
                .into_iter()
                .map(|part| self.part_of(&doc, part))
                .collect::<Result<Vec<_>>>()?,
        };
        let shortened = matches!(
            self.own
                .store
                .receipt(&keyed("original"), &receipt_input("revise", &revision))?,
            Receipt::Repeat(_)
        );
        if !shortened {
            let current = self.own.current_bytes(&doc)?;
            let fresh = sha256_hex(&current) == version;
            self.revision(&revision, &current, fresh)?;
            if !fresh {
                let mut response = self.revise(&revision)?;
                let mut saved = Vec::new();
                for (i, part) in parts.iter().enumerate() {
                    let input = receipt_input("save", part);
                    if let Receipt::Repeat(part) =
                        self.own.store.receipt(&keyed(&i.to_string()), &input)?
                    {
                        saved.push(part);
                    }
                }
                response["parts"] = json!(saved);
                return Ok(response);
            }
        }
        if settled.is_none() {
            for part in &parts {
                self.planned(part, "")?;
            }
            let settled = json!(parts.iter().map(|p| &p.0).collect::<Vec<_>>());
            self.own
                .store
                .keep_receipt(&keyed("parts"), &input, &settled, now_seconds())?;
        }
        // The parts first, so that no text is ever missing if the split is
        // interrupted. Keys of their own keep a repeat from saving a part
        // twice.
        let mut saved = Vec::new();
        for (i, mut part) in parts.into_iter().enumerate() {
            part.0.insert("key".into(), json!(keyed(&i.to_string())));
            saved.push(self.save_once(part)?);
        }
        revision.0.insert("key".into(), json!(keyed("original")));
        let mut response = self.with_receipt("revise", revision, Self::revise)?;
        response["parts"] = json!(saved);
        response["repeat"] = json!(false);
        Ok(response)
    }

    fn part_of(&self, doc: &Doc, mut part: Request) -> Result<Request> {
        if part.str("destination")?.is_none() {
            let beside = Path::new(&doc.path).with_file_name(document_name(&part)?);
            part.0.insert("destination".into(), json!(slash(&beside)));
        }
        let classification = self.own.classification(doc, &self.own.vocabulary_now()?)?;
        for facet in ["topics", "tags"] {
            let mut values = classification.values(facet);
            values.extend(part.strings(facet)?);
            part.0.insert(facet.into(), json!(values));
        }
        let mut related = part.strings("related")?;
        related.push(doc.id.clone());
        part.0.insert("related".into(), json!(related));
        Ok(part)
    }

    fn trash(&self) -> Result<Value> {
        let mut found = Vec::new();
        for trashed in self.own.trash.all()? {
            let discarded = self.own.store.discarded(&trashed.id)?;
            let (at, into) = discarded.map_or((None, None), |(at, into)| (Some(at), into));
            let source = String::from_utf8_lossy(&trashed.bytes);
            let parsed = text::parse(&source);
            let title = text::field(parsed.front, "title")
                .or_else(|| text::title(parsed.body))
                .unwrap_or_else(|| "Untitled".into());
            found.push((
                at,
                json!({
                    "reference": trashed.id,
                    "title": title,
                    "path": trashed.file.to_string_lossy(),
                    "relative_path": trashed.path,
                    "version": sha256_hex(&trashed.bytes),
                    "trashed_at": at.map(|at| rfc3339(at / 1000)),
                    "merged_into": into,
                }),
            ));
        }
        found.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        let documents: Vec<Value> = found.into_iter().map(|(_, entry)| entry).collect();
        Ok(json!({ "documents": documents }))
    }

    fn restore(&mut self, request: &Request) -> Result<Value> {
        let reference = request.required("reference")?;
        let trashed = self
            .own
            .trash
            .find(reference)?
            .ok_or(ArchiveError::NotInTrash)?;
        self.own.scan()?;
        if self.own.index.doc(&trashed.id)?.is_some() {
            return Err(ArchiveError::AmbiguousCopy);
        }
        let root = self.own.paths.archive_dir().to_path_buf();
        let target = match request.str("destination")? {
            Some(destination) => {
                let mut path = relative_destination(destination)?;
                if destination.ends_with('/') {
                    path.push(Path::new(&trashed.path).file_name().unwrap_or_default());
                }
                markdown_file(&path)?;
                if root.join(&path).exists() {
                    return Err(ArchiveError::InvalidDestination(
                        "a file already exists there".into(),
                    ));
                }
                path
            }
            None => free_path(&root, Path::new(&trashed.path)),
        };
        inside_archive(&root, &target)?;
        let to = root.join(&target);
        std::fs::create_dir_all(to.parent().unwrap_or(&root))?;
        self.own.trash.put_back(&trashed, &to)?;
        let target = slash(&target);
        self.own.store.restore(&trashed.id)?;
        if written_identity(&trashed.bytes).is_none() {
            self.own.store.set_path_id(&target, &trashed.id)?;
        }
        Ok(self.saved(&trashed.id, &target, &trashed.bytes, false))
    }

    fn purge(&mut self, request: &Request) -> Result<Value> {
        let references = request.strings("references")?;
        if references.is_empty() {
            return Err(ArchiveError::malformed(
                "references must name what to erase",
            ));
        }
        if !references.iter().all(|id| self.own.trash.holds(id)) {
            return Err(ArchiveError::NotInTrash);
        }
        for id in &references {
            if self.own.trash.holds(id) {
                self.own.trash.erase(id)?;
            }
            self.own.store.forget_texts(id)?;
        }
        self.own.index.finish_removals()?;
        Ok(json!({ "purged": references }))
    }

    /// Brings the pages under `Browse/` in line with the collection. A page
    /// someone edited stays as it is.
    fn write_pages(&self) -> Result<Value> {
        let vocabulary = self.own.vocabulary_now()?;
        let mut lists = Lists::default();
        for doc in self.own.index.docs()? {
            let classification = self.own.classification(&doc, &vocabulary)?;
            for topic in classification.values("topics") {
                let topic = vocabulary.canonical_topic(&topic);
                lists.add("Topics", &topic, &doc.title, &doc.path);
            }
            for tag in classification.values("tags") {
                lists.add("Tags", &tag, &doc.title, &doc.path);
            }
        }
        let root = self.own.paths.archive_dir();
        let pages = lists.pages(root)?;
        let (mut written, mut unchanged, mut removed) = (0, 0, 0);
        let mut edited = BTreeSet::new();
        // First, because a page whose name changed only in case would
        // otherwise lead to the file just written for it.
        for path in browse::written(root)? {
            if pages.contains_key(&path) {
                continue;
            }
            match browse::existing(&root.join(&path))? {
                Existing::Untouched(bytes) if exchange(&root.join(&path), Some(&bytes), None)? => {
                    removed += 1;
                }
                Existing::Untouched(_) | Existing::Kept => {
                    edited.insert(slash(&path));
                }
                Existing::Nothing => {}
            }
        }
        for (path, content) in &pages {
            inside_archive(root, path)?;
            let seen = match browse::existing(&root.join(path))? {
                Existing::Untouched(bytes) if bytes == content.as_bytes() => {
                    unchanged += 1;
                    continue;
                }
                Existing::Untouched(bytes) => Some(bytes),
                Existing::Nothing => None,
                Existing::Kept => {
                    edited.insert(slash(path));
                    continue;
                }
            };
            if exchange(&root.join(path), seen.as_deref(), Some(content.as_bytes()))? {
                written += 1;
            } else {
                edited.insert(slash(path));
            }
        }
        Ok(json!({
            "folder": self.own.absolute(browse::FOLDER),
            "written": written,
            "unchanged": unchanged,
            "removed": removed,
            "edited": edited,
        }))
    }

    fn update_pages(&self) -> Result<Value> {
        if browse::written(self.own.paths.archive_dir())?.is_empty() {
            return Ok(Value::Null);
        }
        self.write_pages()
    }

    fn refresh(&mut self) -> Result<Value> {
        let scan = self.own.scan()?;
        // What the scan found is reported only once, whatever the pages do.
        let pages = self
            .update_pages()
            .unwrap_or_else(|error| error.to_response());
        Ok(json!({
            "browse": pages,
            "changed": scan.changed,
            "moved": scan.moved,
            "added": scan.added,
            "removed": scan.removed,
            "unreadable": scan.unreadable,
            "ambiguous": scan.ambiguous,
            "last_scan": self.own.index.last_scan()?.map(rfc3339),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_written_to_since_it_was_seen_is_neither_replaced_nor_removed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("page.md");
        std::fs::write(&path, "theirs").unwrap();
        assert!(!exchange(&path, Some(b"seen"), Some(b"new")).unwrap());
        assert!(!exchange(&path, Some(b"seen"), None).unwrap());
        assert!(!exchange(&path, None, Some(b"new")).unwrap());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "theirs");
        assert!(exchange(&path, Some(b"theirs"), Some(b"new")).unwrap());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
        assert!(exchange(&path, Some(b"new"), None).unwrap());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_document_edited_after_its_version_was_checked_is_not_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path().join("data"), dir.path().join("archive"));
        let mut archive = Archive::open(paths).unwrap();
        let saved = archive.handle("save", json!({ "key": "k", "text": "# Note\n" }));
        let doc = archive
            .own
            .doc_by_id(saved["reference"].as_str().unwrap())
            .unwrap();
        let path = saved["path"].as_str().unwrap();
        std::fs::write(path, "# Note\n\nA late edit.\n").unwrap();
        let moved = archive
            .set_aside(&doc, saved["version"].as_str().unwrap(), None)
            .unwrap();
        assert_eq!(moved, None);
        assert_eq!(
            std::fs::read_to_string(path).unwrap(),
            "# Note\n\nA late edit.\n"
        );
        assert!(!archive.own.trash.holds(&doc.id));
    }
}
