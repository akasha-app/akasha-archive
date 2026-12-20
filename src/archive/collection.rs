use super::references::qualified;
use super::{Request, derived_id, markdown_file, new_id, relative_destination, slash};
use crate::browse;
use crate::error::{ArchiveError, Result};
use crate::index::{Doc, Index};
use crate::paths::{Paths, create_private_dir, own_private_dir};
use crate::rules::{Classification, Rules, Vocabulary};
use crate::store::{PairState, Store};
use crate::text::{normalize, sha256_hex, written_identity};
use crate::time::now_seconds;
use crate::trash::Trash;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Holds what is kept beside the documents and has to go with them.
const METADATA: &str = ".akasha";
const TRASH: &str = "trash";

#[derive(Default)]
pub(super) struct Scan {
    pub changed: Vec<Value>,
    pub moved: Vec<Value>,
    pub added: Vec<Value>,
    pub removed: Vec<Value>,
    pub unreadable: Vec<Value>,
    pub ambiguous: Vec<Value>,
}

/// The documents of one archive and what is known about them. Nothing here
/// changes a document or a choice, so this is all that exists for a reference.
pub(super) struct Collection {
    root: PathBuf,
    pub index_dir: PathBuf,
    pub store: Store,
    pub index: Index,
    pub rules: Rules,
    pub trash: Trash,
    /// The name of the reference, unless this is the own archive.
    pub record: Option<String>,
}

impl Collection {
    pub fn open(paths: &Paths, root: PathBuf) -> Result<Self> {
        let metadata = root.join(METADATA);
        // The folder of Archive first, for what is made below it.
        for dir in [
            &paths.component(),
            &metadata,
            &paths.cache(),
            &paths.local(),
        ] {
            own_private_dir(dir)?;
        }
        let store = Store::open(&paths.local(), &metadata, &new_id()?)?;
        store.purge_receipts(now_seconds())?;
        let index_dir = paths.index_dir(&root);
        let collection = Self {
            store,
            index: Index::open(&index_dir)?,
            rules: Rules::load(&metadata)?,
            trash: Trash::new(metadata.join(TRASH)),
            root,
            index_dir,
            record: None,
        };
        if collection.index.last_scan()?.is_none() {
            collection.scan()?;
        }
        Ok(collection)
    }

    /// Reads a reference as it is now, with an index in `index_dir`, and tells
    /// whether all of it could be read. None when its choices or rules cannot
    /// be, since they could change what every lookup finds.
    pub fn follow(name: &str, root: PathBuf, index_dir: PathBuf) -> Result<Option<(Self, bool)>> {
        if std::fs::read_dir(&root).is_err() {
            return Ok(None);
        }
        let metadata = root.join(METADATA);
        let Ok((store, whole)) = Store::follow(&metadata) else {
            return Ok(None);
        };
        let Ok(rules) = Rules::load(&metadata) else {
            return Ok(None);
        };
        let collection = Self {
            store,
            index: Index::open(&index_dir)?,
            rules,
            trash: Trash::new(metadata.join(TRASH)),
            root,
            index_dir,
            record: Some(name.to_string()),
        };
        let scan = collection.scan()?;
        Ok(Some((collection, whole && scan.unreadable.is_empty())))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Tells where something comes from, unless it is the own archive. Its
    /// reference then begins with the name, so that it can be used as it is.
    pub fn marked(&self, mut entry: Value) -> Value {
        if let Some(name) = &self.record {
            if let Some(id) = entry["reference"].as_str() {
                entry["reference"] = json!(qualified(name, id));
            }
            entry["record"] = json!(name);
        }
        entry
    }

    pub fn absolute(&self, relative: &str) -> String {
        self.root.join(relative).to_string_lossy().into_owned()
    }

    pub fn vocabulary_now(&self) -> Result<Vocabulary> {
        Ok(Vocabulary::build(
            &self.index.docs()?,
            self.store.all_facet_values("topics")?,
            self.store.all_facet_values("tags")?,
            self.store.aliases()?,
        ))
    }

    pub fn classification(&self, doc: &Doc, vocabulary: &Vocabulary) -> Result<Classification> {
        Ok(Classification::compute(
            doc,
            &self.store.facets(&doc.id)?,
            vocabulary,
            &self.rules,
        ))
    }

    pub fn resolve(&self, request: &Request) -> Result<Doc> {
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

    pub fn put(&self, id: &str, path: &str, bytes: &[u8]) -> Result<()> {
        self.store.set_location(id, path)?;
        self.index.put(id, path, bytes)
    }

    fn holds(&self, doc: &Doc) -> bool {
        std::fs::read(self.root.join(&doc.path))
            .ok()
            .and_then(|bytes| self.identity(&bytes, &doc.path).ok().flatten())
            .is_some_and(|found| found == doc.id)
    }

    /// The document that answers for a reference now: the one that holds
    /// the text of a merged document, or the document itself.
    pub fn followed(&self, id: &str) -> Result<String> {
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

    pub fn doc_by_id(&self, reference: &str) -> Result<Doc> {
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

    pub fn current_bytes(&self, doc: &Doc) -> Result<Vec<u8>> {
        std::fs::read(self.root.join(&doc.path)).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => ArchiveError::UnknownReference,
            std::io::ErrorKind::PermissionDenied => ArchiveError::Unreadable,
            _ => e.into(),
        })
    }

    pub fn resolves(&self, target: Option<&str>) -> Result<bool> {
        let Some(target) = target else {
            return Ok(false);
        };
        if !self.root.join(target).exists() {
            return Ok(false);
        }
        if markdown_file(Path::new(target)).is_err() {
            return Ok(true);
        }
        Ok(self.index.doc_at(target)?.is_some())
    }

    pub fn unresolved(&self, id: &str) -> Result<Vec<String>> {
        let mut found = Vec::new();
        for link in self.index.links_from(id)? {
            if !self.resolves(link.target.as_deref())? {
                found.push(link.raw);
            }
        }
        Ok(found)
    }

    pub fn affected_links(&self, doc: &Doc) -> Result<Vec<Value>> {
        Ok(self
            .index
            .linking_to(&doc.path)?
            .into_iter()
            .filter(|src| *src != doc.id)
            .filter_map(|src| self.index.doc(&src).ok().flatten())
            .map(|d| json!({ "reference": d.id, "relative_path": d.path }))
            .collect())
    }

    pub fn file_changed(&self, doc: &Doc) -> bool {
        std::fs::read(self.root.join(&doc.path))
            .map(|bytes| sha256_hex(&bytes) != doc.version)
            .unwrap_or(true)
    }

    pub fn read(&self, request: &Request) -> Result<Value> {
        let doc = self.resolve(request)?;
        let bytes = self.current_bytes(&doc)?;
        let vocabulary = self.vocabulary_now()?;
        let replaced = self
            .store
            .replaced(&doc.id)?
            .map(|b| String::from_utf8_lossy(&b).into_owned());
        Ok(self.marked(json!({
            "reference": doc.id,
            "path": self.absolute(&doc.path),
            "relative_path": doc.path,
            "title": doc.title,
            "version": sha256_hex(&bytes),
            "changed": sha256_hex(&bytes) != doc.version,
            "text": String::from_utf8_lossy(&bytes),
            "classification": self.classification(&doc, &vocabulary)?.to_json(),
            "replaced": replaced,
        })))
    }

    pub fn related(&self, request: &Request) -> Result<Value> {
        let doc = self.resolve(request)?;
        let entry = |d: &Doc| {
            self.marked(json!({ "reference": d.id, "relative_path": d.path, "title": d.title }))
        };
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
        Ok(self.marked(json!({
            "reference": doc.id,
            "links": links,
            "unresolved": unresolved,
            "backlinks": backlinks,
            "shared": shared,
            "confirmed": confirmed,
            "suggested": suggested,
        })))
    }

    /// The topics and the tags that begin with a normalized prefix.
    pub fn names(&self, prefix: &str) -> Result<(Vec<Value>, Vec<Value>)> {
        let vocabulary = self.vocabulary_now()?;
        let topics: Vec<Value> = vocabulary
            .topics
            .iter()
            .filter(|t| {
                std::iter::once(&t.name)
                    .chain(&t.aliases)
                    .any(|n| normalize(n).starts_with(prefix))
            })
            .map(|t| self.marked(json!({ "name": t.name, "aliases": t.aliases })))
            .collect();
        let tags: Vec<Value> = vocabulary
            .tags
            .iter()
            .filter(|t| normalize(t).starts_with(prefix))
            .map(|t| self.marked(json!({ "name": t })))
            .collect();
        Ok((topics, tags))
    }

    pub fn scan(&self) -> Result<Scan> {
        let _turn = self.index.turn();
        self.store.take_in()?;
        let root = self.root.clone();
        if self.record.is_none() {
            create_private_dir(&root)?;
        }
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
                self.index.remove(id)?;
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
        if self.record.is_some() {
            // Nobody purges here what went away in a reference.
            self.index.finish_removals()?;
        }
        Ok(scan)
    }
}
