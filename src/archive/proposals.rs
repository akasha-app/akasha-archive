use super::{Archive, DEFAULT_LIMIT, Request, free_path, relative_destination, slash};
use crate::error::{ArchiveError, Result};
use crate::index::Doc;
use crate::rules::{Classification, Vocabulary};
use crate::store::Mark;
use crate::text::{self, normalize, sha256_hex};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// Rejected proposals are marks like rejected topics, so that they reach
/// every computer the same way.
const DESTINATION: &str = "destination";
const LINK: &str = "link";

struct Repair {
    /// The link as Related lists it.
    link: String,
    replacement: String,
    /// The path it leads to in the archive.
    target: String,
    places: Vec<Range<usize>>,
}

fn folder(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// Whether Archive itself files documents in this folder. Any other folder
/// was the reader's choice.
fn is_filed_by_archive(folder: &str) -> bool {
    match folder.split('/').collect::<Vec<_>>()[..] {
        ["Inbox"] | ["Topics", _] => true,
        ["Diary", year, month] => text::is_date(&format!("{year}-{month}-01")),
        _ => false,
    }
}

/// Where the document would be filed today, and why.
fn home(doc: &Doc, classification: &Classification) -> Option<(PathBuf, Value)> {
    let name = doc.path.rsplit('/').next().unwrap_or(&doc.path);
    if classification.single("kind", false) == Some("diary") {
        let (date, source) = classification.date.value.as_ref()?;
        if !text::is_date(date) {
            return None;
        }
        let name = if name.starts_with(date.as_str()) {
            name.to_string()
        } else {
            format!("{date} {name}")
        };
        return Some((
            super::diary_folder(date).join(name),
            json!({ "facet": "date", "value": date, "sources": [source] }),
        ));
    }
    let [topic] = classification.topics.as_slice() else {
        return None;
    };
    Some((
        super::topic_folder(&topic.value).join(name),
        json!({ "facet": "topics", "value": topic.value, "sources": topic.sources }),
    ))
}

impl Archive {
    fn is_rejected(&self, doc: &Doc, facet: &str, value: &str) -> Result<bool> {
        Ok(self.own.store.facets(&doc.id)?.iter().any(|f| {
            f.facet == facet && f.mark == Mark::Rejected && normalize(&f.value) == normalize(value)
        }))
    }

    fn better_home(&self, doc: &Doc, vocabulary: &Vocabulary) -> Result<Option<Value>> {
        let current = folder(&doc.path);
        if !is_filed_by_archive(current) {
            return Ok(None);
        }
        let classification = self.own.classification(doc, vocabulary)?;
        let Some((wanted, reason)) = home(doc, &classification) else {
            return Ok(None);
        };
        let wanted_folder = slash(wanted.parent().unwrap_or(Path::new("")));
        if normalize(&wanted_folder) == normalize(current)
            || self.is_rejected(doc, DESTINATION, &wanted_folder)?
            || super::inside_archive(self.own.paths.archive_dir(), &wanted).is_err()
        {
            return Ok(None);
        }
        Ok(Some(json!({
            "reference": doc.id,
            "relative_path": doc.path,
            "title": doc.title,
            "destination": slash(&free_path(self.own.paths.archive_dir(), &wanted)),
            "version": doc.version,
            "reason": reason,
            "affected_links": self.own.affected_links(doc)?,
        })))
    }

    pub(super) fn propose(&mut self, request: &Request) -> Result<Value> {
        let limit = request.limit()?.unwrap_or(DEFAULT_LIMIT);
        self.own.scan()?;
        let vocabulary = self.own.vocabulary_now()?;
        let formers = self.own.store.formers()?;
        let mut more = false;
        let (mut moves, mut repairs) = (Vec::new(), Vec::new());
        for doc in self.own.index.docs()? {
            if more && moves.len() == limit && repairs.len() == limit {
                break;
            }
            if let Some(offer) = self.better_home(&doc, &vocabulary)? {
                if moves.len() < limit {
                    moves.push(offer);
                } else {
                    more = true;
                }
            }
            let Some(offer) = self.offered_repairs(&doc, &formers)? else {
                continue;
            };
            if repairs.len() < limit {
                repairs.push(offer);
            } else {
                more = true;
            }
        }
        Ok(json!({ "moves": moves, "repairs": repairs, "more": more }))
    }

    fn offered_repairs(&self, doc: &Doc, formers: &[(String, String)]) -> Result<Option<Value>> {
        if self.own.unresolved(&doc.id)?.is_empty() {
            return Ok(None);
        }
        let Ok(bytes) = self.own.current_bytes(doc) else {
            return Ok(None);
        };
        let mut repairs = self.repairs(doc, &bytes, formers)?;
        self.drop_rejected(doc, &mut repairs)?;
        Ok((!repairs.is_empty()).then(|| preview(doc, &sha256_hex(&bytes), &repairs)))
    }

    fn drop_rejected(&self, doc: &Doc, repairs: &mut Vec<Repair>) -> Result<()> {
        let mut kept = Vec::new();
        for repair in repairs.drain(..) {
            if !self.is_rejected(doc, LINK, &repair.link)? {
                kept.push(repair);
            }
        }
        *repairs = kept;
        Ok(())
    }

    /// The broken links whose target can be told from where the documents
    /// were before. `formers` holds the past paths with their documents.
    fn repairs(
        &self,
        doc: &Doc,
        bytes: &[u8],
        formers: &[(String, String)],
    ) -> Result<Vec<Repair>> {
        let Ok(content) = std::str::from_utf8(bytes) else {
            return Ok(Vec::new());
        };
        let offset = text::body_start(content);
        let body = &content[offset..];
        let mut found: BTreeMap<String, Repair> = BTreeMap::new();
        let mut keep = |link: String, at: Range<usize>, to: Option<(String, String)>| {
            let Some((target, replacement)) = to else {
                return;
            };
            found
                .entry(link.clone())
                .or_insert_with(|| Repair {
                    link,
                    replacement,
                    target,
                    places: Vec::new(),
                })
                .places
                .push(at.start + offset..at.end + offset);
        };
        for at in text::editable_links(body) {
            let link = &body[at.clone()];
            let to = self.meant_by_path(doc, link, formers)?.map(|target| {
                let replacement = text::relative_link(folder(&doc.path), &target);
                (target, replacement)
            });
            keep(link.to_string(), at, to);
        }
        for at in text::editable_names(body) {
            let name = &body[at.clone()];
            let to = match self.meant_by_name(name, formers)? {
                Some(target) => self.name_for(&target)?.map(|name| (target, name)),
                None => None,
            };
            keep(format!("[[{name}]]"), at, to);
        }
        Ok(found.into_values().collect())
    }

    fn present_path(&self, id: &str) -> Result<Option<String>> {
        Ok(self.own.index.doc(&self.own.followed(id)?)?.map(|d| d.path))
    }

    fn meant_by_path(
        &self,
        doc: &Doc,
        link: &str,
        formers: &[(String, String)],
    ) -> Result<Option<String>> {
        let from = |folder: &str| {
            text::resolve_relative(Path::new(folder), link).map(|target| slash(&target))
        };
        let here = from(folder(&doc.path));
        if self.own.resolves(here.as_deref())? {
            return Ok(None);
        }
        let past_folders = formers
            .iter()
            .filter(|(_, id)| *id == doc.id)
            .map(|(path, _)| folder(path));
        let places: BTreeSet<String> = here
            .into_iter()
            .chain(past_folders.filter_map(from))
            .collect();
        let mut meant = BTreeSet::new();
        for place in places {
            if self.own.resolves(Some(&place))? {
                meant.insert(place);
                continue;
            }
            for (_, id) in formers.iter().filter(|(path, _)| *path == place) {
                meant.extend(self.present_path(id)?);
            }
        }
        Ok(only(meant))
    }

    fn meant_by_name(&self, name: &str, formers: &[(String, String)]) -> Result<Option<String>> {
        let name = text::link_name(name);
        if self.own.index.is_named(&name)? {
            return Ok(None);
        }
        let mut meant = BTreeSet::new();
        for (path, id) in formers {
            let path = text::link_name(path);
            let stem = path.rsplit('/').next().unwrap_or(&path);
            if path == name || stem == name {
                meant.extend(self.present_path(id)?);
            }
        }
        Ok(only(meant))
    }

    /// What to write between double brackets to mean this document.
    fn name_for(&self, path: &str) -> Result<Option<String>> {
        let whole = path.strip_suffix(".md").unwrap_or(path);
        let stem = whole.rsplit('/').next().unwrap_or(whole);
        for name in [stem, whole] {
            if !name.contains(['[', ']', '|', '#', '`', '\\'])
                && self
                    .own
                    .index
                    .path_named(&text::link_name(name))?
                    .is_some_and(|found| found == path)
            {
                return Ok(Some(name.to_string()));
            }
        }
        Ok(None)
    }

    pub(super) fn repair(&mut self, request: &Request) -> Result<Value> {
        self.own.scan()?;
        let doc = self.own.resolve(request)?;
        let current = self.own.current_bytes(&doc)?;
        let current_version = sha256_hex(&current);
        let version = request.str("version")?;
        if version.is_some_and(|version| version != current_version) {
            return Ok(json!({
                "repaired": false,
                "outcome": "stale",
                "reference": doc.id,
                "relative_path": doc.path,
                "current_version": current_version,
            }));
        }
        let mut repairs = self.repairs(&doc, &current, &self.own.store.formers()?)?;
        let named = request.strings("links")?;
        if named.is_empty() {
            self.drop_rejected(&doc, &mut repairs)?;
        } else if named.iter().all(|n| repairs.iter().any(|r| r.link == *n)) {
            repairs.retain(|r| named.contains(&r.link));
        } else {
            return Err(ArchiveError::malformed(
                "links must name links that can be repaired",
            ));
        }
        let mut response = preview(&doc, &current_version, &repairs);
        response["repaired"] = json!(false);
        if version.is_none() || repairs.is_empty() {
            return Ok(response);
        }
        let mut text = String::from_utf8_lossy(&current).into_owned();
        let mut places: Vec<(&Range<usize>, &str)> = repairs
            .iter()
            .flat_map(|r| r.places.iter().map(|at| (at, r.replacement.as_str())))
            .collect();
        places.sort_by_key(|(at, _)| std::cmp::Reverse(at.start));
        for (at, replacement) in places {
            text.replace_range(at.clone(), replacement);
        }
        let mut done = self.replace(&doc, &current, text.clone().into_bytes(), &text)?;
        done["repaired"] = json!(done["outcome"] == "applied");
        done["links"] = response["links"].take();
        Ok(done)
    }

    /// Records what the reader thinks of a proposed move or link repair.
    /// None when the request names neither.
    pub(super) fn decide_proposal(
        &mut self,
        request: &Request,
        verdict: &str,
    ) -> Result<Option<Value>> {
        let (facet, value) = match (request.str("destination")?, request.str("link")?) {
            (None, None) => return Ok(None),
            (Some(destination), None) => {
                let path = slash(&relative_destination(destination)?);
                let home = if destination.ends_with('/') {
                    path.as_str()
                } else {
                    folder(&path)
                };
                (DESTINATION, home.to_string())
            }
            (None, Some(link)) => (LINK, link.to_string()),
            _ => {
                return Err(ArchiveError::malformed(
                    "give either a destination or a link",
                ));
            }
        };
        let doc = self.own.resolve(request)?;
        match verdict {
            "reject" => self
                .own
                .store
                .mark(&doc.id, facet, &value, Mark::Rejected)?,
            "undo" => self
                .own
                .store
                .unmark(&doc.id, facet, Some(&value), Mark::Rejected)?,
            _ => {
                return Err(ArchiveError::malformed(
                    "accept a proposal with move or repair",
                ));
            }
        }
        Ok(Some(json!({ "decided": verdict, "reference": doc.id })))
    }
}

fn only(mut found: BTreeSet<String>) -> Option<String> {
    let first = found.pop_first()?;
    found.is_empty().then_some(first)
}

fn preview(doc: &Doc, version: &str, repairs: &[Repair]) -> Value {
    let links: Vec<Value> = repairs
        .iter()
        .map(|r| json!({ "link": r.link, "replacement": r.replacement, "target": r.target }))
        .collect();
    json!({
        "reference": doc.id,
        "relative_path": doc.path,
        "version": version,
        "links": links,
    })
}
