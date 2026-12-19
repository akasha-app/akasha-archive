use crate::browse::{self, Existing, Lists};
use crate::embedder::{Common, Embedder, ORDINARY, center, fuse, is_japanese, likeness};
use crate::error::{ArchiveError, Result};
use crate::index::{Doc, Embedded, Hit, Index, Passage, Pending};
use crate::paths::{Paths, create_private_dir, own_private_dir};
use crate::rules::{Classification, Rules, Vocabulary};
use crate::store::{Mark, PROPOSAL_PREFIX, PairState, RETRY_PERIOD_DAYS, Receipt, Store};
use crate::text::{self, ID_FIELD, normalize, sha256_hex, written_identity};
use crate::time::{now_seconds, rfc3339};
use crate::trash::Trash;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

mod proposals;

const DEFAULT_LIMIT: usize = 10;
const PASSAGES_PER_RESULT: usize = 3;
const SIMILARITY_THRESHOLD: f64 = 0.1;

/// The most passages a lookup embeds before it answers. More than that wait
/// for `embed`, so that no lookup takes minutes.
const CATCH_UP: usize = 64;
const EMBEDDED_AT_ONCE: usize = 192;

/// Begins the request keys Archive makes for the steps of one request.
const OWN_KEY: char = '\u{1f}';

pub struct Archive {
    paths: Paths,
    store: Store,
    index: Index,
    rules: Rules,
    trash: Trash,
    embedder: Option<Box<dyn Embedder>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Both,
    Text,
    Semantic,
}

/// What a semantic lookup starts from.
enum Cue<'a> {
    Query(&'a str),
    Quote(&'a str),
    Document { id: &'a str, heading: &'a [String] },
}

/// The documents whose text matches, the best first, with their matching
/// sections.
#[derive(Default)]
struct TextMatches {
    docs: Vec<(String, Vec<Hit>)>,
    /// No document holds every word of the query.
    loose: bool,
}

/// A document and its passage closest in meaning.
struct Near {
    doc: String,
    passage: Passage,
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

    fn mode(&self) -> Result<Mode> {
        match self.str("mode")? {
            None => Ok(Mode::Both),
            Some("text") => Ok(Mode::Text),
            Some("semantic") => Ok(Mode::Semantic),
            Some(_) => Err(ArchiveError::malformed("mode must be text or semantic")),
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

#[derive(Default)]
struct Scan {
    changed: Vec<Value>,
    moved: Vec<Value>,
    added: Vec<Value>,
    removed: Vec<Value>,
    unreadable: Vec<Value>,
    ambiguous: Vec<Value>,
}

struct Filters {
    folder: Option<String>,
    date_from: Option<String>,
    date_to: Option<String>,
    kind: Option<String>,
    topic: Option<String>,
    tag: Option<String>,
    explicit_only: bool,
}

impl Filters {
    fn parse(value: Option<&Value>) -> Result<Self> {
        let request = Request::new(value.cloned().unwrap_or_else(|| json!({})))?;
        let owned = |key: &str| request.str(key).map(|v| v.map(str::to_string));
        Ok(Self {
            folder: owned("folder")?.map(|f| f.trim_matches('/').to_string()),
            date_from: request.date("date_from")?.map(str::to_string),
            date_to: request.date("date_to")?.map(str::to_string),
            kind: owned("kind")?,
            topic: owned("topic")?,
            tag: owned("tag")?,
            explicit_only: request
                .0
                .get("explicit_only")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }

    fn accepts(&self, doc: &Doc, c: &Classification, vocabulary: &Vocabulary) -> bool {
        if let Some(folder) = &self.folder
            && !folder.is_empty()
            && !doc.path.starts_with(&format!("{folder}/"))
        {
            return false;
        }
        if self.date_from.is_some() || self.date_to.is_some() {
            let Some(date) = c.single("date", self.explicit_only) else {
                return false;
            };
            if self.date_from.as_deref().is_some_and(|from| date < from)
                || self.date_to.as_deref().is_some_and(|to| date > to)
            {
                return false;
            }
        }
        if let Some(kind) = &self.kind
            && c.single("kind", self.explicit_only)
                .is_none_or(|k| normalize(k) != normalize(kind))
        {
            return false;
        }
        if let Some(topic) = &self.topic
            && !c.has(
                "topics",
                &vocabulary.canonical_topic(topic),
                self.explicit_only,
            )
        {
            return false;
        }
        if let Some(tag) = &self.tag
            && !c.has("tags", tag, self.explicit_only)
        {
            return false;
        }
        true
    }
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
        own_private_dir(&paths.metadata_dir())?;
        own_private_dir(&paths.indexes_dir())?;
        own_private_dir(&paths.states_dir())?;
        let store = Store::open(&paths.state_dir(), &paths.metadata_dir(), &new_id()?)?;
        store.purge_receipts(now_seconds())?;
        let index = Index::open(&paths.index_dir())?;
        let rules = Rules::load(&paths.metadata_dir())?;
        let mut archive = Self {
            trash: Trash::new(paths.trash_dir()),
            paths,
            store,
            index,
            rules,
            embedder,
        };
        if archive.index.last_scan()?.is_none() {
            archive.scan()?;
        }
        Ok(archive)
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
                self.scan()?;
                self.write_pages()
            }
            "status" => self.status(),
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
        if self.store.started_save(&key)?.is_some() {
            return Err(ArchiveError::KeyReused);
        }
        let response = run(self, &request)?;
        self.store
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
        let (id, written) = match self.store.started_save(&key)? {
            Some((started, _)) if started != input => return Err(ArchiveError::KeyReused),
            Some((_, id)) => {
                let written = self.interrupted_save(&id)?;
                (id, written)
            }
            None => {
                let id = new_id()?;
                self.store.start_save(&key, &input, &id, now_seconds())?;
                (id, None)
            }
        };
        let response = match written {
            Some(response) => response,
            None => match self.save(&request, &id) {
                Ok(response) => response,
                Err(error) => {
                    self.store.finish_save(&key)?;
                    return Err(error);
                }
            },
        };
        self.store
            .keep_receipt(&key, &input, &response, now_seconds())?;
        self.store.finish_save(&key)?;
        Ok(response)
    }

    fn interrupted_save(&mut self, id: &str) -> Result<Option<Value>> {
        let scan = self.scan()?;
        let Some(doc) = self.index.doc(id)? else {
            if self.store.is_retired(id)? {
                return Err(ArchiveError::Removed);
            }
            if !scan.unreadable.is_empty() {
                return Err(ArchiveError::Unreadable);
            }
            return Ok(None);
        };
        let bytes = self.current_bytes(&doc)?;
        Ok(Some(self.saved(id, &doc.path, &bytes, true)))
    }

    fn repeated(&mut self, key: &str, input: &str) -> Result<Option<Value>> {
        match self.store.receipt(key, input)? {
            Receipt::New => Ok(None),
            Receipt::Reused => Err(ArchiveError::KeyReused),
            Receipt::Repeat(mut response) => {
                response["repeat"] = json!(true);
                if response.get("remaining").is_some() {
                    self.scan()?;
                    if let Some(id) = response["reference"].as_str().map(str::to_string)
                        && self.index.doc(&id)?.is_some()
                    {
                        response.as_object_mut().map(|r| r.remove("remaining"));
                        response["unresolved_links"] = json!(self.unresolved(&id)?);
                        self.store
                            .keep_receipt(key, input, &response, now_seconds())?;
                    }
                }
                if let Some(id) = response["reference"].as_str()
                    && let Some(doc) = self.index.doc(id)?
                {
                    response["relative_path"] = json!(doc.path);
                    response["path"] = json!(self.absolute(&doc.path));
                }
                Ok(Some(response))
            }
        }
    }

    fn absolute(&self, relative: &str) -> String {
        self.paths
            .archive_dir()
            .join(relative)
            .to_string_lossy()
            .into_owned()
    }

    fn vocabulary_now(&self) -> Result<Vocabulary> {
        Ok(Vocabulary::build(
            &self.index.docs()?,
            self.store.all_facet_values("topics")?,
            self.store.all_facet_values("tags")?,
            self.store.aliases()?,
        ))
    }

    fn classification(&self, doc: &Doc, vocabulary: &Vocabulary) -> Result<Classification> {
        Ok(Classification::compute(
            doc,
            &self.store.facets(&doc.id)?,
            vocabulary,
            &self.rules,
        ))
    }

    fn resolve(&mut self, request: &Request) -> Result<Doc> {
        if let Some(id) = request.str("reference")? {
            return self.doc_by_id(id);
        }
        if let Some(path) = request.str("path")? {
            let path =
                slash(&relative_destination(path).map_err(|_| ArchiveError::UnknownReference)?);
            if self.index.ambiguous_at(&path)?.is_some() {
                return Err(ArchiveError::AmbiguousCopy);
            }
            if let Some(doc) = self.index.doc_at(&path)? {
                return Ok(doc);
            }
            self.scan()?;
            return self
                .index
                .doc_at(&path)?
                .ok_or(ArchiveError::UnknownReference);
        }
        Err(ArchiveError::malformed("reference or path is required"))
    }

    fn identity(&self, bytes: &[u8], path: &str) -> Result<Option<String>> {
        match written_identity(bytes) {
            Some(id) => Ok(Some(id)),
            None => self.store.path_id(path),
        }
    }

    fn assign_identity(&self, path: &str) -> Result<String> {
        let candidate = derived_id(path);
        let elsewhere = |found: Option<String>| found.is_some_and(|p| p != path);
        let taken = elsewhere(self.store.location(&candidate)?)
            || elsewhere(self.store.path_of_id(&candidate)?)
            || elsewhere(self.index.doc(&candidate)?.map(|d| d.path))
            || self.store.is_retired(&candidate)?
            || self.index.is_removed(&candidate)?;
        let id = if taken {
            format!("p{}", &new_id()?[..24])
        } else {
            candidate
        };
        self.store.assume_path_id(path, &id)?;
        Ok(id)
    }

    fn put(&self, id: &str, path: &str, bytes: &[u8]) -> Result<()> {
        self.store.set_location(id, path)?;
        self.index.put(id, path, bytes)
    }

    fn holds(&self, doc: &Doc) -> bool {
        std::fs::read(self.paths.archive_dir().join(&doc.path))
            .ok()
            .and_then(|bytes| self.identity(&bytes, &doc.path).ok().flatten())
            .is_some_and(|found| found == doc.id)
    }

    /// The document that answers for a reference now: the one that holds
    /// the text of a merged document, or the document itself.
    fn followed(&self, id: &str) -> Result<String> {
        let mut id = id.to_string();
        // Merges made apart on two computers can lead in a circle.
        let mut seen = HashSet::new();
        while self.index.doc(&id)?.is_none() && seen.insert(id.clone()) {
            match self.store.discarded(&id)? {
                Some((_, Some(into))) => id = into,
                _ => break,
            }
        }
        Ok(id)
    }

    fn doc_by_id(&mut self, reference: &str) -> Result<Doc> {
        if let Some(doc) = self.index.doc(&self.followed(reference)?)? {
            if self.holds(&doc) {
                return Ok(doc);
            }
            self.scan()?;
        }
        let id = self.followed(reference)?;
        if let Some(doc) = self.index.doc(&id)? {
            return Ok(doc);
        }
        if self.trash.holds(&id) {
            return Err(ArchiveError::Trashed);
        }
        if self.index.is_removed(&id)? || self.store.discarded(&id)?.is_some() {
            return Err(ArchiveError::Removed);
        }
        Err(ArchiveError::UnknownReference)
    }

    fn current_bytes(&self, doc: &Doc) -> Result<Vec<u8>> {
        std::fs::read(self.paths.archive_dir().join(&doc.path)).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => ArchiveError::UnknownReference,
            std::io::ErrorKind::PermissionDenied => ArchiveError::Unreadable,
            _ => e.into(),
        })
    }

    fn resolves(&self, target: Option<&str>) -> Result<bool> {
        let Some(target) = target else {
            return Ok(false);
        };
        if !self.paths.archive_dir().join(target).exists() {
            return Ok(false);
        }
        if markdown_file(Path::new(target)).is_err() {
            return Ok(true);
        }
        Ok(self.index.doc_at(target)?.is_some())
    }

    fn unresolved(&self, id: &str) -> Result<Vec<String>> {
        let mut found = Vec::new();
        for link in self.index.links_from(id)? {
            if !self.resolves(link.target.as_deref())? {
                found.push(link.raw);
            }
        }
        Ok(found)
    }

    fn finish_indexing(&self, id: &str, path: &str, bytes: &[u8], response: &mut Value) {
        match self.put(id, path, bytes).and_then(|()| self.unresolved(id)) {
            Ok(unresolved) => response["unresolved_links"] = json!(unresolved),
            Err(error) => {
                response["remaining"] = json!([{ "step": "index", "code": error.code() }]);
            }
        }
    }

    fn intended_topics(&self, hints: Vec<String>) -> Result<Vec<String>> {
        let vocabulary = self.vocabulary_now()?;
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
        inside_archive(self.paths.archive_dir(), &wanted)?;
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
            "path": self.absolute(path),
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
        let root = self.paths.archive_dir().to_path_buf();
        let relative = slash(&free_path(&root, &wanted));
        let bytes = content.into_bytes();
        for topic in &topics {
            self.store.mark(id, "topics", topic, Mark::Caller)?;
        }
        for tag in &tags {
            self.store.mark(id, "tags", tag, Mark::Caller)?;
        }
        for other in &related {
            let other = self.followed(other)?;
            if self.store.pair(id, &other)?.is_none() {
                self.store
                    .set_pair(id, &other, Some(PairState::Suggested))?;
            }
        }
        write_atomically(&root.join(&relative), &bytes)?;
        Ok(self.saved(id, &relative, &bytes, false))
    }

    fn read(&mut self, request: &Request) -> Result<Value> {
        if let Some(reference) = request.str("reference")?
            && reference.starts_with(PROPOSAL_PREFIX)
        {
            let (document, text) = self
                .store
                .proposal(reference)?
                .ok_or(ArchiveError::UnknownReference)?;
            return Ok(json!({ "reference": reference, "document": document, "text": text }));
        }
        let doc = self.resolve(request)?;
        let bytes = self.current_bytes(&doc)?;
        let vocabulary = self.vocabulary_now()?;
        let replaced = self
            .store
            .replaced(&doc.id)?
            .map(|b| String::from_utf8_lossy(&b).into_owned());
        Ok(json!({
            "reference": doc.id,
            "path": self.absolute(&doc.path),
            "relative_path": doc.path,
            "title": doc.title,
            "version": sha256_hex(&bytes),
            "changed": sha256_hex(&bytes) != doc.version,
            "text": String::from_utf8_lossy(&bytes),
            "classification": self.classification(&doc, &vocabulary)?.to_json(),
            "replaced": replaced,
        }))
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
        let doc = self.resolve(request)?;
        let version = request.required("version")?;
        let current = self.current_bytes(&doc)?;
        let fresh = sha256_hex(&current) == version;
        let Revision { text, proposal } = self.revision(request, &current, fresh)?;
        let revised = match text {
            Some(revised) if fresh => revised,
            _ => {
                let proposal = self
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
        let path = self.paths.archive_dir().join(&doc.path);
        let staged = stage(&path, &bytes)?;
        let kept_separately = |archive: &Self| -> Result<Value> {
            let _ = std::fs::remove_file(&staged);
            let proposal = archive.store.keep_proposal(&doc.id, proposal, now)?;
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
        if let Err(error) = self.store.keep_replaced(&doc.id, &replaced) {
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
            "path": self.absolute(&doc.path),
            "relative_path": doc.path,
            "version": sha256_hex(&bytes),
            "unresolved_links": [],
            "repeat": false,
        });
        self.finish_indexing(&doc.id, &doc.path, &bytes, &mut response);
        Ok(response)
    }

    fn classify(&mut self, request: &Request) -> Result<Value> {
        let doc = self.resolve(request)?;
        if let Some(set) = request.0.get("set") {
            let set = Request::new(set.clone())?;
            if let Some(date) = set.date("date")? {
                self.store.mark(&doc.id, "date", date, Mark::Explicit)?;
            }
            if let Some(kind) = set.str("kind")? {
                self.store.mark(&doc.id, "kind", kind, Mark::Explicit)?;
            }
            for facet in ["topics", "tags"] {
                for value in set.strings(facet)? {
                    self.store
                        .unmark(&doc.id, facet, Some(&value), Mark::Rejected)?;
                    self.store.mark(&doc.id, facet, &value, Mark::Explicit)?;
                }
            }
        }
        if let Some(clear) = request.0.get("clear") {
            let clear = Request::new(clear.clone())?;
            for facet in ["date", "kind"] {
                if clear.0.get(facet).and_then(Value::as_bool).unwrap_or(false) {
                    self.store.unmark(&doc.id, facet, None, Mark::Explicit)?;
                }
            }
            for facet in ["topics", "tags"] {
                for value in clear.strings(facet)? {
                    self.store
                        .unmark(&doc.id, facet, Some(&value), Mark::Explicit)?;
                    self.store
                        .unmark(&doc.id, facet, Some(&value), Mark::Caller)?;
                }
            }
        }
        let vocabulary = self.vocabulary_now()?;
        Ok(json!({
            "reference": doc.id,
            "classification": self.classification(&doc, &vocabulary)?.to_json(),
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
                .push(json!({ "id": self.store.add_suggestion(&body)?, "suggestion": body }));
        }
        if request.str("reference")?.is_some() || request.str("path")?.is_some() {
            let doc = self.resolve(request)?;
            for facet in ["topics", "tags"] {
                for value in request.strings(facet)? {
                    self.store.mark(&doc.id, facet, &value, Mark::Caller)?;
                    let body = json!({ "reference": doc.id, "facet": facet, "value": value });
                    suggestions.push(
                        json!({ "id": self.store.add_suggestion(&body)?, "suggestion": body }),
                    );
                }
            }
            for other in request.strings("related")? {
                let other = self.doc_by_id(&other)?.id;
                if self.store.pair(&doc.id, &other)?.is_none() {
                    self.store
                        .set_pair(&doc.id, &other, Some(PairState::Suggested))?;
                }
                let body = json!({ "pair": [doc.id, other] });
                suggestions
                    .push(json!({ "id": self.store.add_suggestion(&body)?, "suggestion": body }));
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
                .store
                .suggestion(id)?
                .ok_or_else(|| ArchiveError::malformed("unknown suggestion"))?;
            let mut target = Request::new(body)?;
            target.0.insert("verdict".into(), json!(verdict));
            let response = self.decide(&target)?;
            self.store.settle_suggestion(id, verdict)?;
            return Ok(response);
        }
        if let Some(alias) = request.0.get("alias") {
            let alias = Request::new(alias.clone())?;
            let (topic, name) = (alias.required("topic")?, alias.required("alias")?);
            match verdict {
                "confirm" => self.store.add_alias(topic, name)?,
                _ => self.store.remove_alias(topic, name)?,
            }
            return Ok(json!({ "decided": verdict }));
        }
        if let Some(pair) = request.0.get("pair") {
            let pair = strings(Some(pair), "pair")?;
            let [a, b] = pair.as_slice() else {
                return Err(ArchiveError::malformed("pair must name two references"));
            };
            let (a, b) = (&self.doc_by_id(a)?.id, &self.doc_by_id(b)?.id);
            if a == b {
                return Err(ArchiveError::malformed("pair must name two documents"));
            }
            let state = match verdict {
                "confirm" => Some(PairState::Confirmed),
                "reject" => Some(PairState::Rejected),
                _ => None,
            };
            self.store.set_pair(a, b, state)?;
            return Ok(json!({ "decided": verdict, "pair": [a, b] }));
        }
        if let Some(copy) = request.str("copy")? {
            return self.decide_copy(request.required("original")?, copy, verdict);
        }
        if let Some(response) = self.decide_proposal(request, verdict)? {
            return Ok(response);
        }
        let doc = self.resolve(request)?;
        let facet = facet_name(request.required("facet")?)?;
        let value = request.required("value")?;
        match verdict {
            "confirm" => {
                self.store
                    .unmark(&doc.id, facet, Some(value), Mark::Rejected)?;
                self.store.mark(&doc.id, facet, value, Mark::Explicit)?;
            }
            "reject" => {
                self.store
                    .unmark(&doc.id, facet, Some(value), Mark::Explicit)?;
                self.store.mark(&doc.id, facet, value, Mark::Rejected)?;
            }
            _ => {
                self.store
                    .unmark(&doc.id, facet, Some(value), Mark::Explicit)?;
                self.store
                    .unmark(&doc.id, facet, Some(value), Mark::Rejected)?;
            }
        }
        let vocabulary = self.vocabulary_now()?;
        Ok(json!({
            "decided": verdict,
            "reference": doc.id,
            "classification": self.classification(&doc, &vocabulary)?.to_json(),
        }))
    }

    fn decide_copy(&mut self, original: &str, copy: &str, verdict: &str) -> Result<Value> {
        let copy = slash(&relative_destination(copy)?);
        if self.index.ambiguous_at(&copy)?.as_deref() != Some(original) {
            return Err(ArchiveError::malformed(
                "the copy is not reported as carrying that identity",
            ));
        }
        if verdict != "confirm" {
            return Err(ArchiveError::malformed(
                "a reported copy can only be confirmed as a separate document",
            ));
        }
        let path = self.paths.archive_dir().join(&copy);
        let current = std::fs::read(&path)?;
        let id = new_id()?;
        let bytes = text::with_fields(&String::from_utf8_lossy(&current), &[(ID_FIELD, Some(&id))])
            .into_bytes();
        write_atomically(&path, &bytes)?;
        self.put(&id, &copy, &bytes)?;
        self.index.clear_ambiguous(&copy)?;
        Ok(json!({
            "decided": verdict,
            "reference": id,
            "relative_path": copy,
            "version": sha256_hex(&bytes),
        }))
    }

    fn relocate(&mut self, request: &Request) -> Result<Value> {
        let doc = self.resolve(request)?;
        let destination = request.required("destination")?;
        let mut target = relative_destination(destination)?;
        if destination.ends_with('/') {
            target.push(Path::new(&doc.path).file_name().unwrap_or_default());
        }
        markdown_file(&target)?;
        inside_archive(self.paths.archive_dir(), &target)?;
        let target = slash(&target);
        let root = self.paths.archive_dir().to_path_buf();
        if target != doc.path && root.join(&target).exists() {
            return Err(ArchiveError::InvalidDestination(
                "a file already exists there".into(),
            ));
        }
        let current = self.current_bytes(&doc)?;
        let current_version = sha256_hex(&current);
        let affected = self.affected_links(&doc)?;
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
                self.store.set_path_id(&target, &doc.id)?;
            }
            self.put(&doc.id, &target, &current)?;
        }
        Ok(json!({
            "moved": true,
            "outcome": "applied",
            "reference": doc.id,
            "path": self.absolute(&target),
            "relative_path": target,
            "version": current_version,
            "affected_links": affected,
        }))
    }

    fn affected_links(&self, doc: &Doc) -> Result<Vec<Value>> {
        Ok(self
            .index
            .linking_to(&doc.path)?
            .into_iter()
            .filter(|src| *src != doc.id)
            .filter_map(|src| self.index.doc(&src).ok().flatten())
            .map(|d| json!({ "reference": d.id, "relative_path": d.path }))
            .collect())
    }

    /// The document a request wants out of the way. A reference that now
    /// leads to the document holding the merged text must not take that one.
    fn leaving(&mut self, request: &Request) -> Result<Doc> {
        let doc = self.resolve(request)?;
        if let Some(reference) = request.str("reference")?
            && reference != doc.id
        {
            return Err(if self.trash.holds(reference) {
                ArchiveError::Trashed
            } else {
                ArchiveError::Removed
            });
        }
        // At the next scan a copy would take over the reference, as if the
        // document had come back by itself.
        if self.index.has_copies(&doc.id)? || self.trash.holds(&doc.id) {
            return Err(ArchiveError::AmbiguousCopy);
        }
        Ok(doc)
    }

    /// None when the file changed after the caller's version was checked;
    /// it then stays where it was.
    fn set_aside(&self, doc: &Doc, version: &str, into: Option<&str>) -> Result<Option<PathBuf>> {
        let from = self.paths.archive_dir().join(&doc.path);
        let file = self.trash.take(&doc.id, &doc.path, &from)?;
        // Only the moved file is safe from another write by path.
        if let Some(moved) = self.trash.find(&doc.id)?
            && sha256_hex(&moved.bytes) != version
        {
            self.trash.put_back(&moved, &from)?;
            return Ok(None);
        }
        self.store.discard(&doc.id, into)?;
        self.index.remove(&doc.id, &doc.path)?;
        Ok(Some(file))
    }

    fn remove(&mut self, request: &Request) -> Result<Value> {
        self.scan()?;
        let doc = self.leaving(request)?;
        let current_version = sha256_hex(&self.current_bytes(&doc)?);
        let affected = self.affected_links(&doc)?;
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
                "current_version": sha256_hex(&self.current_bytes(&doc)?),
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
            let current_version = sha256_hex(&self.current_bytes(&doc)?);
            sources.push(Source {
                doc,
                current_version,
                version: entry.str("version")?.map(str::to_string),
            });
        }
        Ok(sources)
    }

    fn merge(&mut self, request: &Request) -> Result<Value> {
        self.scan()?;
        let target = self.resolve(request)?;
        let sources = self.sources(request, &target)?;
        let current = self.current_bytes(&target)?;
        let current_version = sha256_hex(&current);
        let Some(version) = request.str("version")? else {
            let sources = sources
                .iter()
                .map(|s| {
                    Ok(json!({
                        "reference": s.doc.id,
                        "relative_path": s.doc.path,
                        "version": s.current_version,
                        "affected_links": self.affected_links(&s.doc)?,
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
                response["proposal"] = json!(self.store.keep_proposal(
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
                "path": self.absolute(&target.path),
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
                "affected_links": self.affected_links(&source.doc)?,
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
            response["unresolved_links"] = json!(self.unresolved(&target.id)?);
        }
        Ok(response)
    }

    /// Everything arrives as a suggestion, even what was decided for the
    /// source: nobody has decided it for the document that remains.
    fn carry_over(&self, from: &Doc, to: &str, sources: &[Source]) -> Result<()> {
        let vocabulary = self.vocabulary_now()?;
        let classification = self.classification(from, &vocabulary)?;
        for facet in ["topics", "tags"] {
            for value in classification.values(facet) {
                self.store.mark(to, facet, &value, Mark::Caller)?;
            }
        }
        for (other, state) in self.store.pairs_of(&from.id)? {
            let other = self.followed(&other)?;
            if state != PairState::Rejected
                && other != to
                && sources.iter().all(|s| s.doc.id != other)
                && self.store.pair(to, &other)?.is_none()
            {
                self.store
                    .set_pair(to, &other, Some(PairState::Suggested))?;
            }
        }
        Ok(())
    }

    fn split(&mut self, request: &Request, key: &str) -> Result<Value> {
        let doc = self.resolve(request)?;
        let version = request.required("version")?;
        let mut revision = Request(request.0.clone());
        revision.0.remove("parts");
        let wanted = request.requests("parts")?;
        let keyed = |name: &str| format!("{OWN_KEY}split:{key}:{name}");
        // What a part inherits is settled once: shortening the original can
        // change it, and a repeat must save the same parts again.
        let input = receipt_input("split", request);
        let settled = match self.store.receipt(&keyed("parts"), &input)? {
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
            self.store
                .receipt(&keyed("original"), &receipt_input("revise", &revision))?,
            Receipt::Repeat(_)
        );
        if !shortened {
            let current = self.current_bytes(&doc)?;
            let fresh = sha256_hex(&current) == version;
            self.revision(&revision, &current, fresh)?;
            if !fresh {
                let mut response = self.revise(&revision)?;
                let mut saved = Vec::new();
                for (i, part) in parts.iter().enumerate() {
                    let input = receipt_input("save", part);
                    if let Receipt::Repeat(part) =
                        self.store.receipt(&keyed(&i.to_string()), &input)?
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
            self.store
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
        let classification = self.classification(doc, &self.vocabulary_now()?)?;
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
        for trashed in self.trash.all()? {
            let discarded = self.store.discarded(&trashed.id)?;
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
            .trash
            .find(reference)?
            .ok_or(ArchiveError::NotInTrash)?;
        self.scan()?;
        if self.index.doc(&trashed.id)?.is_some() {
            return Err(ArchiveError::AmbiguousCopy);
        }
        let root = self.paths.archive_dir().to_path_buf();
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
        self.trash.put_back(&trashed, &to)?;
        let target = slash(&target);
        self.store.restore(&trashed.id)?;
        if written_identity(&trashed.bytes).is_none() {
            self.store.set_path_id(&target, &trashed.id)?;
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
        if !references.iter().all(|id| self.trash.holds(id)) {
            return Err(ArchiveError::NotInTrash);
        }
        for id in &references {
            if self.trash.holds(id) {
                self.trash.erase(id)?;
            }
            self.store.forget_texts(id)?;
        }
        self.index.forget_unused_vectors()?;
        Ok(json!({ "purged": references }))
    }

    fn passage(hit: &Hit, needles: &[String]) -> Value {
        json!({ "heading": hit.heading, "excerpt": text::excerpt(&text::prose(&hit.original), needles) })
    }

    fn file_changed(&self, doc: &Doc) -> bool {
        std::fs::read(self.paths.archive_dir().join(&doc.path))
            .map(|bytes| sha256_hex(&bytes) != doc.version)
            .unwrap_or(true)
    }

    fn page(&self, request: &Request, results: Vec<Value>, semantic: &str) -> Result<Value> {
        let limit = request.limit()?.unwrap_or(DEFAULT_LIMIT);
        let offset = request.cursor()?;
        let more = results.len() > offset + limit;
        let page: Vec<Value> = results.into_iter().skip(offset).take(limit).collect();
        let last_scan = self.index.last_scan()?.map(rfc3339);
        Ok(json!({
            "results": page,
            "more": more,
            "cursor": more.then(|| (offset + limit).to_string()),
            "sources": { "text": "available", "semantic": semantic },
            "last_scan": last_scan,
        }))
    }

    /// How much of the collection a semantic lookup covers.
    fn semantic_source(&self) -> Result<&'static str> {
        Ok(match &self.embedder {
            None => "unavailable",
            Some(embedder) if self.index.pending(embedder.model())? > 0 => "partial",
            Some(_) => "available",
        })
    }

    fn embed(&mut self, request: &Request) -> Result<Value> {
        let limit = request.limit()?.unwrap_or(usize::MAX);
        let embedded = self.embed_pending(None, limit)?;
        self.index.forget_unused_vectors()?;
        let remaining = match &self.embedder {
            Some(embedder) => self.index.pending(embedder.model())?,
            None => 0,
        };
        Ok(json!({ "embedded": embedded, "remaining": remaining }))
    }

    /// Kept after each batch, so an interrupted run loses little.
    fn embed_pending(&mut self, doc: Option<&str>, limit: usize) -> Result<usize> {
        let embedder = self
            .embedder
            .as_mut()
            .ok_or(ArchiveError::SemanticUnavailable)?;
        let mut embedded = 0;
        while embedded < limit {
            let batch = EMBEDDED_AT_ONCE.min(limit - embedded);
            let pending = self.index.next_pending(embedder.model(), doc, batch)?;
            if pending.is_empty() {
                break;
            }
            let inputs: Vec<&str> = pending.iter().map(|p| p.input.as_str()).collect();
            let vectors = embedder.passages(&inputs)?;
            if vectors.len() != pending.len() {
                return Err(ArchiveError::SemanticUnavailable);
            }
            self.index
                .keep_vectors(embedder.model(), &pending, &vectors)?;
            embedded += pending.len();
        }
        Ok(embedded)
    }

    /// The documents closest in meaning, each once, and how much of the
    /// collection was covered.
    fn near(
        &mut self,
        cue: &Cue<'_>,
        accepts: impl Fn(&str) -> bool,
    ) -> Result<(Vec<Near>, &'static str)> {
        let pending = match &self.embedder {
            Some(embedder) => self.index.pending(embedder.model())?,
            None => return Err(ArchiveError::SemanticUnavailable),
        };
        if (1..=CATCH_UP).contains(&pending) {
            self.embed_pending(None, CATCH_UP)?;
            self.index.forget_unused_vectors()?;
        }
        if let Cue::Document { id, .. } = cue {
            self.embed_pending(Some(id), usize::MAX)?;
        }
        let ordinary = self.ordinary()?;
        let embedder = self
            .embedder
            .as_mut()
            .ok_or(ArchiveError::SemanticUnavailable)?;
        let threshold = embedder.threshold();
        let mut vectors = self.index.vectors(embedder.model())?;
        let common = Common::of(
            &ordinary,
            vectors.iter().map(|v| (v.japanese, v.vector.as_slice())),
        );
        for embedded in &mut vectors {
            common.leave_out(embedded.japanese, &mut embedded.vector);
        }
        let wanted = match cue {
            Cue::Query(query) => {
                let mut vector = embedder.query(query)?;
                common.leave_out(is_japanese(query), &mut vector);
                Some(vector)
            }
            Cue::Quote(quote) => {
                let passages = text::passages(quote);
                let passages: Vec<&str> = passages.iter().map(String::as_str).collect();
                let mut parts = embedder.passages(&passages)?;
                for (passage, vector) in passages.iter().zip(&mut parts) {
                    common.leave_out(is_japanese(passage), vector);
                }
                center(&parts)
            }
            Cue::Document { id, heading } => self.center_of(id, heading, &vectors)?,
        };
        let mut best: HashMap<&str, (f32, i64)> = HashMap::new();
        for (wanted, embedded) in wanted
            .iter()
            .flat_map(|w| vectors.iter().map(move |v| (w, v)))
        {
            let likeness = likeness(wanted, &embedded.vector);
            let closer = best
                .get(embedded.doc.as_str())
                .is_none_or(|(known, _)| likeness > *known);
            if likeness >= threshold && closer && accepts(&embedded.doc) {
                best.insert(&embedded.doc, (likeness, embedded.passage));
            }
        }
        let mut best: Vec<(&str, (f32, i64))> = best.into_iter().collect();
        best.sort_by(|(_, a), (_, b)| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let mut near = Vec::new();
        for (doc, (_, passage)) in best {
            if let Some(passage) = self.index.passage(passage)? {
                near.push(Near {
                    doc: doc.to_string(),
                    passage,
                });
            }
        }
        Ok((near, self.semantic_source()?))
    }

    /// The vectors of the ordinary sentences, embedded once per model.
    fn ordinary(&mut self) -> Result<Vec<Vec<f32>>> {
        let embedder = self
            .embedder
            .as_mut()
            .ok_or(ArchiveError::SemanticUnavailable)?;
        let sentences = ORDINARY.map(Pending::ordinary);
        let known = sentences
            .iter()
            .filter_map(|s| self.index.vector(embedder.model(), &s.key).transpose())
            .collect::<Result<Vec<_>>>()?;
        if known.len() == sentences.len() {
            return Ok(known);
        }
        let vectors = embedder.passages(&ORDINARY)?;
        if vectors.len() != sentences.len() {
            return Err(ArchiveError::SemanticUnavailable);
        }
        self.index
            .keep_vectors(embedder.model(), &sentences, &vectors)?;
        Ok(vectors)
    }

    fn center_of(
        &self,
        id: &str,
        heading: &[String],
        vectors: &[Embedded],
    ) -> Result<Option<Vec<f32>>> {
        let mut parts = Vec::new();
        for embedded in vectors.iter().filter(|v| v.doc == id) {
            let wanted = heading.is_empty()
                || self
                    .index
                    .passage(embedded.passage)?
                    .is_some_and(|p| p.heading == heading);
            if wanted {
                parts.push(embedded.vector.clone());
            }
        }
        Ok(center(&parts))
    }

    /// Semantic matches when the mode asks for them. An ordinary lookup goes
    /// on without them when the model cannot be used.
    fn near_if_wanted(
        &mut self,
        mode: Mode,
        cue: &Cue<'_>,
        accepts: impl Fn(&str) -> bool,
    ) -> Result<(Vec<Near>, &'static str)> {
        if mode == Mode::Text {
            return Ok((Vec::new(), self.semantic_source()?));
        }
        match self.near(cue, accepts) {
            Err(ArchiveError::SemanticUnavailable) if mode == Mode::Both => {
                Ok((Vec::new(), "unavailable"))
            }
            found => found,
        }
    }

    fn near_passage(near: &Near) -> Value {
        json!({ "heading": near.passage.heading, "excerpt": text::opening(&near.passage.text) })
    }

    fn reasons(text: bool, semantic: bool) -> Value {
        let sources = [(text, "text"), (semantic, "semantic")];
        sources
            .into_iter()
            .filter(|(contributed, _)| *contributed)
            .map(|(_, source)| json!({ "source": source }))
            .collect()
    }

    fn search(&mut self, request: &Request) -> Result<Value> {
        let mode = request.mode()?;
        if mode == Mode::Semantic && self.embedder.is_none() {
            return Err(ArchiveError::SemanticUnavailable);
        }
        let filters = Filters::parse(request.0.get("filters"))?;
        let vocabulary = self.vocabulary_now()?;
        let mut accepted: HashMap<String, Doc> = HashMap::new();
        for doc in self.index.docs()? {
            if filters.accepts(&doc, &self.classification(&doc, &vocabulary)?, &vocabulary) {
                accepted.insert(doc.id.clone(), doc);
            }
        }
        let query = request.str("query")?.unwrap_or_default();
        let phrase = normalize(query)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if phrase.is_empty() {
            let mut docs: Vec<&Doc> = accepted.values().collect();
            docs.sort_by(|a, b| a.path.cmp(&b.path));
            let results = docs
                .into_iter()
                .map(|doc| {
                    json!({
                        "reference": doc.id,
                        "relative_path": doc.path,
                        "title": doc.title,
                        "changed": self.file_changed(doc),
                        "passages": [],
                        "more_passages": false,
                        "reasons": [{ "source": "filter" }],
                    })
                })
                .collect();
            return self.page(request, results, self.semantic_source()?);
        }
        let mut words: Vec<String> = phrase
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.chars().count() >= 3)
            .map(str::to_string)
            .collect();
        words.dedup();
        let needles: Vec<String> = std::iter::once(phrase.clone())
            .chain(words.iter().cloned())
            .collect();
        let by_text = match mode {
            Mode::Semantic => TextMatches::default(),
            Mode::Both | Mode::Text => self.matching_text(&phrase, &words, &accepted)?,
        };
        let (near, semantic) =
            self.near_if_wanted(mode, &Cue::Query(query), |id| accepted.contains_key(id))?;
        let text: Vec<String> = by_text.docs.iter().map(|(id, _)| id.clone()).collect();
        let meaning: Vec<String> = near.iter().map(|n| n.doc.clone()).collect();
        // Sharing a few words with a question says less than answering it.
        let order = if by_text.loose {
            fuse(&meaning, &text)
        } else {
            fuse(&text, &meaning)
        };
        let mut hits: HashMap<String, Vec<Hit>> = by_text.docs.into_iter().collect();
        let near: HashMap<&str, &Near> = near.iter().map(|n| (n.doc.as_str(), n)).collect();
        let mut results = Vec::new();
        for id in order {
            let doc = &accepted[&id];
            let hits = hits.remove(&id).unwrap_or_default();
            let mut passages: Vec<Value> = hits
                .iter()
                .take(PASSAGES_PER_RESULT)
                .map(|h| Self::passage(h, &needles))
                .collect();
            if let Some(near) = near.get(id.as_str()) {
                let passage = Self::near_passage(near);
                let shown = passages.iter().any(|p| p["heading"] == passage["heading"]);
                if !shown && passages.len() < PASSAGES_PER_RESULT {
                    passages.push(passage);
                }
            }
            results.push(json!({
                "reference": doc.id,
                "relative_path": doc.path,
                "title": doc.title,
                "changed": self.file_changed(doc),
                "passages": passages,
                "more_passages": hits.len() > PASSAGES_PER_RESULT,
                "reasons": Self::reasons(!hits.is_empty(), near.contains_key(id.as_str())),
            }));
        }
        self.page(request, results, semantic)
    }

    fn matching_text(
        &self,
        phrase: &String,
        words: &[String],
        accepted: &HashMap<String, Doc>,
    ) -> Result<TextMatches> {
        let mut terms = vec![phrase.clone()];
        terms.extend(words.iter().cloned());
        let mut by_doc: BTreeMap<String, Vec<Hit>> = BTreeMap::new();
        for hit in self.index.matching(&terms)? {
            if accepted.contains_key(&hit.doc) {
                by_doc.entry(hit.doc.clone()).or_default().push(hit);
            }
        }
        // Only the strictest tier that matched is returned: ranking every
        // document that shares one word below a verbatim hit would bury the
        // passage the caller quoted under unrelated documents.
        let tier = |hits: &[Hit]| -> u8 {
            if hits.iter().any(|h| h.norm.contains(phrase)) {
                2
            } else if !words.is_empty()
                && words
                    .iter()
                    .all(|w| hits.iter().any(|h| h.norm.contains(w.as_str())))
            {
                1
            } else {
                0
            }
        };
        let best_tier = by_doc.values().map(|hits| tier(hits)).max().unwrap_or(0);
        let section_score = |hit: &Hit| {
            let phrase_hits = hit.norm.matches(phrase.as_str()).count() * 10;
            phrase_hits
                + words
                    .iter()
                    .filter(|w| hit.norm.contains(w.as_str()))
                    .count()
        };
        let mut ranked: Vec<(usize, String, Vec<Hit>)> = by_doc
            .into_iter()
            .filter(|(_, hits)| tier(hits) == best_tier)
            .filter_map(|(id, mut hits)| {
                hits.retain(|h| section_score(h) > 0);
                hits.sort_by_key(|h| std::cmp::Reverse(section_score(h)));
                let score = hits.first().map(&section_score).unwrap_or(0)
                    + hits.iter().map(&section_score).sum::<usize>();
                (!hits.is_empty()).then_some((score, id, hits))
            })
            .collect();
        ranked.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| accepted[&a.1].path.cmp(&accepted[&b.1].path))
        });
        Ok(TextMatches {
            docs: ranked.into_iter().map(|(_, id, hits)| (id, hits)).collect(),
            loose: best_tier == 0,
        })
    }

    fn similar(&mut self, request: &Request) -> Result<Value> {
        let mode = request.mode()?;
        if mode == Mode::Semantic && self.embedder.is_none() {
            return Err(ArchiveError::SemanticUnavailable);
        }
        let quote = request.str("quote")?;
        let heading = strings(request.0.get("heading"), "heading")?;
        let (source_id, sources): (Option<String>, Vec<String>) = match quote {
            Some(quote) => (
                request
                    .str("reference")?
                    .map(|id| self.followed(id))
                    .transpose()?,
                vec![quote.to_string()],
            ),
            None => {
                let doc = self.resolve(request)?;
                let sections: Vec<String> = text::sections(&doc.body)
                    .into_iter()
                    .filter(|s| heading.is_empty() || s.heading == heading)
                    .map(|s| s.prose())
                    .collect();
                if sections.is_empty() {
                    return Err(ArchiveError::malformed("no section has that heading"));
                }
                (Some(doc.id), sections)
            }
        };
        let by_text = match mode {
            Mode::Semantic => Vec::new(),
            Mode::Both | Mode::Text => self.sharing_wording(&sources, source_id.as_deref())?,
        };
        let cue = match (quote, &source_id) {
            (None, Some(id)) => Cue::Document {
                id,
                heading: &heading,
            },
            (quote, _) => Cue::Quote(quote.unwrap_or_default()),
        };
        let (near, semantic) =
            self.near_if_wanted(mode, &cue, |id| Some(id) != source_id.as_deref())?;
        let order = fuse(
            &by_text
                .iter()
                .map(|(_, h)| h.doc.clone())
                .collect::<Vec<_>>(),
            &near.iter().map(|n| n.doc.clone()).collect::<Vec<_>>(),
        );
        let by_text: HashMap<&str, &(f64, Hit)> = by_text
            .iter()
            .map(|hit| (hit.1.doc.as_str(), hit))
            .collect();
        let near: HashMap<&str, &Near> = near.iter().map(|n| (n.doc.as_str(), n)).collect();
        let mut results = Vec::new();
        for id in order {
            let Some(doc) = self.index.doc(&id)? else {
                continue;
            };
            let rejected = match &source_id {
                Some(source) => self.store.pair(source, &id)? == Some(PairState::Rejected),
                None => false,
            };
            let (wording, near) = (by_text.get(id.as_str()), near.get(id.as_str()));
            let passage = match (wording, near) {
                (Some((_, hit)), _) => Self::passage(hit, &[]),
                (None, Some(near)) => Self::near_passage(near),
                (None, None) => continue,
            };
            let score = wording.map_or(0.0, |(score, _)| *score);
            results.push(json!({
                "reference": doc.id,
                "relative_path": doc.path,
                "title": doc.title,
                "changed": self.file_changed(&doc),
                "score": (score * 1000.0).round() / 1000.0,
                "passages": [passage],
                "rejected": rejected,
                "reasons": Self::reasons(wording.is_some(), near.is_some()),
            }));
        }
        self.page(request, results, semantic)
    }

    fn sharing_wording(
        &self,
        sources: &[String],
        source_id: Option<&str>,
    ) -> Result<Vec<(f64, Hit)>> {
        let source_grams: Vec<HashSet<String>> = sources
            .iter()
            .map(|s| text::trigrams(s))
            .filter(|g| !g.is_empty())
            .collect();
        let mut best: HashMap<String, (f64, Hit)> = HashMap::new();
        for hit in self.index.all_sections()? {
            if Some(hit.doc.as_str()) == source_id {
                continue;
            }
            let grams = text::trigrams(&text::prose(&hit.original));
            let score = source_grams
                .iter()
                .map(|g| text::dice(g, &grams))
                .fold(0.0, f64::max);
            if score >= SIMILARITY_THRESHOLD && best.get(&hit.doc).is_none_or(|(s, _)| score > *s) {
                best.insert(hit.doc.clone(), (score, hit));
            }
        }
        let mut ranked: Vec<(f64, Hit)> = best.into_values().collect();
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.doc.cmp(&b.1.doc)));
        Ok(ranked)
    }

    fn related(&mut self, request: &Request) -> Result<Value> {
        let doc = self.resolve(request)?;
        let entry =
            |d: &Doc| json!({ "reference": d.id, "relative_path": d.path, "title": d.title });
        let pairs: HashMap<String, PairState> = self.store.pairs_of(&doc.id)?.into_iter().collect();
        let rejected = |id: &str| pairs.get(id) == Some(&PairState::Rejected);
        let mut links = Vec::new();
        let mut unresolved = Vec::new();
        for link in self.index.links_from(&doc.id)? {
            match link.target.as_deref() {
                Some(target) if self.resolves(Some(target))? => {
                    if let Some(d) = self.index.doc_at(target)?
                        && !links.contains(&entry(&d))
                    {
                        links.push(entry(&d));
                    }
                }
                _ => unresolved.push(link.raw),
            }
        }
        let backlinks = self
            .index
            .linking_to(&doc.path)?
            .into_iter()
            .filter(|id| *id != doc.id)
            .filter_map(|id| self.index.doc(&id).ok().flatten())
            .map(|d| entry(&d))
            .collect::<Vec<_>>();
        let vocabulary = self.vocabulary_now()?;
        let mine = self.classification(&doc, &vocabulary)?;
        let mut shared = Vec::new();
        for other in self.index.docs()? {
            if other.id == doc.id || rejected(&other.id) {
                continue;
            }
            let theirs = self.classification(&other, &vocabulary)?;
            let common = |facet: &str| {
                mine.values(facet)
                    .into_iter()
                    .filter(|v| theirs.has(facet, v, false))
                    .collect::<Vec<_>>()
            };
            let (topics, tags) = (common("topics"), common("tags"));
            if !topics.is_empty() || !tags.is_empty() {
                let mut e = entry(&other);
                e["topics"] = json!(topics);
                e["tags"] = json!(tags);
                shared.push(e);
            }
        }
        let mut suggested = Vec::new();
        let mut confirmed = Vec::new();
        for (other, state) in &pairs {
            let Some(d) = self.index.doc(other)? else {
                continue;
            };
            match state {
                PairState::Suggested => suggested.push(entry(&d)),
                PairState::Confirmed => confirmed.push(entry(&d)),
                PairState::Rejected => {}
            }
        }
        Ok(json!({
            "reference": doc.id,
            "links": links,
            "unresolved": unresolved,
            "backlinks": backlinks,
            "shared": shared,
            "confirmed": confirmed,
            "suggested": suggested,
        }))
    }

    fn vocabulary(&mut self, request: &Request) -> Result<Value> {
        let prefix = normalize(request.str("prefix")?.unwrap_or(""));
        let vocabulary = self.vocabulary_now()?;
        let topics: Vec<Value> = vocabulary
            .topics
            .iter()
            .filter(|t| {
                std::iter::once(&t.name)
                    .chain(&t.aliases)
                    .any(|n| normalize(n).starts_with(&prefix))
            })
            .map(|t| json!({ "name": t.name, "aliases": t.aliases }))
            .collect();
        let tags: Vec<Value> = vocabulary
            .tags
            .iter()
            .filter(|t| normalize(t).starts_with(&prefix))
            .map(|t| json!({ "name": t }))
            .collect();
        Ok(json!({ "topics": topics, "tags": tags }))
    }

    fn status(&mut self) -> Result<Value> {
        Ok(json!({
            "archive_dir": self.paths.archive_dir().to_string_lossy(),
            "index_dir": self.paths.index_dir().to_string_lossy(),
            "documents": self.index.count()?,
            "last_scan": self.index.last_scan()?.map(rfc3339),
            "coverage": {
                "text": "complete",
                "semantic": match self.semantic_source()? {
                    "available" => "complete",
                    other => other,
                },
            },
            "retry_period_days": RETRY_PERIOD_DAYS,
        }))
    }

    /// Brings the pages under `Browse/` in line with the collection. A page
    /// someone edited stays as it is.
    fn write_pages(&self) -> Result<Value> {
        let vocabulary = self.vocabulary_now()?;
        let mut lists = Lists::default();
        for doc in self.index.docs()? {
            let classification = self.classification(&doc, &vocabulary)?;
            for topic in classification.values("topics") {
                let topic = vocabulary.canonical_topic(&topic);
                lists.add("Topics", &topic, &doc.title, &doc.path);
            }
            for tag in classification.values("tags") {
                lists.add("Tags", &tag, &doc.title, &doc.path);
            }
        }
        let root = self.paths.archive_dir();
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
            "folder": self.absolute(browse::FOLDER),
            "written": written,
            "unchanged": unchanged,
            "removed": removed,
            "edited": edited,
        }))
    }

    fn update_pages(&self) -> Result<Value> {
        if browse::written(self.paths.archive_dir())?.is_empty() {
            return Ok(Value::Null);
        }
        self.write_pages()
    }

    fn refresh(&mut self) -> Result<Value> {
        let scan = self.scan()?;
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
            "last_scan": self.index.last_scan()?.map(rfc3339),
        }))
    }

    fn scan(&mut self) -> Result<Scan> {
        self.store.take_in()?;
        let root = self.paths.archive_dir().to_path_buf();
        create_private_dir(&root)?;
        let mut scan = Scan::default();
        let mut files: Vec<(String, Vec<u8>)> = Vec::new();
        let mut unreadable_dirs: Vec<String> = Vec::new();
        let mut unreadable_files: HashSet<String> = HashSet::new();
        let mut pending = vec![PathBuf::new()];
        while let Some(dir) = pending.pop() {
            let entries = match std::fs::read_dir(root.join(&dir)) {
                Ok(entries) => entries,
                Err(_) => {
                    let path = slash(&dir);
                    scan.unreadable.push(json!({ "relative_path": path }));
                    unreadable_dirs.push(path);
                    continue;
                }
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
                    let path = slash(&relative);
                    match std::fs::read(entry.path()) {
                        Ok(bytes) if browse::is_page(&path, &bytes) => {}
                        Ok(bytes) => files.push((path, bytes)),
                        Err(_) => {
                            scan.unreadable.push(json!({ "relative_path": path }));
                            unreadable_files.insert(path);
                        }
                    }
                }
            }
        }
        files.sort_by(|a, b| a.0.cmp(&b.0));
        let mut by_id: BTreeMap<String, Vec<(String, Vec<u8>)>> = BTreeMap::new();
        for (path, bytes) in files {
            let id = match self.identity(&bytes, &path)? {
                Some(id) => id,
                // Another computer may have taken a file that had not
                // reached it for a removed one. Here it never went away.
                None => match self.index.doc_at(&path)? {
                    Some(doc) if doc.id.starts_with('p') => {
                        // With a path elsewhere it was moved there, and the
                        // move of the file is still to arrive.
                        if self.store.path_of_id(&doc.id)?.is_none()
                            && self.store.discarded(&doc.id)?.is_none()
                        {
                            self.store.assume_path_id(&path, &doc.id)?;
                        }
                        doc.id
                    }
                    _ => self.assign_identity(&path)?,
                },
            };
            by_id.entry(id).or_default().push((path, bytes));
        }
        let indexed: HashMap<String, Doc> = self
            .index
            .docs()?
            .into_iter()
            .map(|d| (d.id.clone(), d))
            .collect();
        let mut ambiguous = Vec::new();
        for (id, mut copies) in by_id.iter().map(|(k, v)| (k.clone(), v.clone())) {
            let known = indexed.get(&id);
            let last_path = match known {
                Some(doc) => Some(doc.path.clone()),
                None => self.store.location(&id)?,
            };
            let original = last_path
                .and_then(|last| copies.iter().position(|(p, _)| *p == last))
                // A synchronizing service names the copy it sets aside after
                // the original, with something added.
                .or_else(|| (0..copies.len()).min_by_key(|i| copies[*i].0.len()))
                .unwrap_or(0);
            let (path, bytes) = copies.remove(original);
            for (copy, _) in copies {
                scan.ambiguous
                    .push(json!({ "relative_path": copy, "reference": id }));
                ambiguous.push((copy, id.clone()));
            }
            let entry = json!({ "relative_path": path, "reference": id });
            match known {
                None => {
                    self.put(&id, &path, &bytes)?;
                    scan.added.push(entry);
                }
                Some(doc) if doc.path != path => {
                    self.put(&id, &path, &bytes)?;
                    scan.moved.push(entry);
                }
                Some(doc) if doc.version != sha256_hex(&bytes) => {
                    self.put(&id, &path, &bytes)?;
                    scan.changed.push(entry);
                }
                Some(_) => {}
            }
        }
        let hidden = |path: &str| {
            unreadable_files.contains(path)
                || unreadable_dirs
                    .iter()
                    .any(|d| d.is_empty() || path.starts_with(&format!("{d}/")))
        };
        for (path, id) in self.store.path_ids()? {
            // A file this computer never saw may still be on its way here.
            let seen = self.store.location(&id)?.is_some();
            if seen && !by_id.contains_key(&id) && !indexed.contains_key(&id) && !hidden(&path) {
                self.store.forget_identity(&id, &path)?;
            }
        }
        for (id, doc) in &indexed {
            if by_id.contains_key(id) {
                continue;
            }
            if !hidden(&doc.path) {
                self.index.remove(id, &doc.path)?;
                let moved = self.store.path_of_id(id)?.is_some_and(|p| p != doc.path);
                if moved || self.store.discarded(id)?.is_some() {
                    // Its file is still on its way to the new path, or
                    // someone already decided where it went.
                    self.store.forget_location(id)?;
                } else {
                    self.store.forget_identity(id, &doc.path)?;
                }
                scan.removed
                    .push(json!({ "relative_path": doc.path, "reference": id }));
            }
        }
        self.index.set_ambiguous(&ambiguous)?;
        self.index.set_last_scan(now_seconds())?;
        Ok(scan)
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
        assert!(!archive.trash.holds(&doc.id));
    }
}
