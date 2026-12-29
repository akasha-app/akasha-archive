use super::{Archive, Collection, DEFAULT_LIMIT, Request, strings};
use crate::embedder::{Common, Embedder, ORDINARY, center, fuse, is_japanese, likeness};
use crate::error::{ArchiveError, Result};
use crate::index::{Doc, Hit, Index, Passage, Pending};
use crate::rules::{Classification, Vocabulary};
use crate::store::{PairState, RETRY_PERIOD_DAYS};
use crate::text::{self, normalize};
use crate::time::rfc3339;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

const PASSAGES_PER_RESULT: usize = 3;
const SIMILARITY_THRESHOLD: f64 = 0.1;

/// The most passages of an archive a lookup embeds before it answers. More
/// than that wait for `embed`, so that no lookup takes minutes.
const CATCH_UP: usize = 64;
const EMBEDDED_AT_ONCE: usize = 192;

/// Told to a caller who could take an unanswered question for an empty
/// archive.
#[cfg(feature = "local-search")]
const WITHOUT_MEANING: &str = "Nothing holds all of this wording, and searching by meaning is \
     off. Try other words, or run `akasha-archive install model` (a download of about 130 MB) \
     to find documents that say it differently.";
#[cfg(not(feature = "local-search"))]
const WITHOUT_MEANING: &str = "Nothing holds all of this wording, and this build cannot search \
     by meaning. Try other words.";

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Both,
    Text,
    Semantic,
}

/// A document of one of the archives a lookup covers, by the position of the
/// archive among them. Two archives can use the same reference.
type Key = (usize, String);

/// What a semantic lookup starts from.
enum Cue<'a> {
    Query(&'a str),
    Quote(&'a str),
    Document {
        collection: &'a Collection,
        id: &'a str,
        heading: &'a [String],
    },
}

/// The documents whose text matches, the best first, with their matching
/// sections.
#[derive(Default)]
struct TextMatches {
    docs: Vec<(Key, Vec<Hit>)>,
    closeness: Closeness,
}

/// How much of the query the best documents hold.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Closeness {
    #[default]
    SomeWords,
    Words,
    Phrase,
}

impl Closeness {
    fn name(self) -> &'static str {
        match self {
            Self::SomeWords => "some_words",
            Self::Words => "words",
            Self::Phrase => "phrase",
        }
    }
}

/// A document and its passage closest in meaning.
struct Near {
    key: Key,
    passage: Passage,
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

fn mode(request: &Request) -> Result<Mode> {
    match request.str("mode")? {
        None => Ok(Mode::Both),
        Some("text") => Ok(Mode::Text),
        Some("semantic") => Ok(Mode::Semantic),
        Some(_) => Err(ArchiveError::malformed("mode must be text or semantic")),
    }
}

fn passage(hit: &Hit, needles: &[String]) -> Value {
    json!({ "heading": hit.heading, "excerpt": text::excerpt(&text::prose(&hit.original), needles) })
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

/// How much of the archives a semantic lookup covers.
fn coverage(embedder: &dyn Embedder, collections: &[&Collection]) -> Result<&'static str> {
    for collection in collections {
        if collection.index.pending(embedder.model())? > 0 {
            return Ok("partial");
        }
    }
    Ok("available")
}

/// Kept after each batch, so an interrupted run loses little.
fn embed_pending(
    embedder: &mut dyn Embedder,
    index: &Index,
    doc: Option<&str>,
    limit: usize,
) -> Result<usize> {
    let mut embedded = 0;
    while embedded < limit {
        let batch = EMBEDDED_AT_ONCE.min(limit - embedded);
        let pending = index.next_pending(embedder.model(), doc, batch)?;
        if pending.is_empty() {
            break;
        }
        let inputs: Vec<&str> = pending.iter().map(|p| p.input.as_str()).collect();
        let vectors = embedder.passages(&inputs)?;
        if vectors.len() != pending.len() {
            return Err(ArchiveError::SemanticUnavailable);
        }
        index.keep_vectors(embedder.model(), &pending, &vectors)?;
        embedded += pending.len();
    }
    Ok(embedded)
}

/// The vectors of the ordinary sentences, embedded once per model.
fn ordinary(embedder: &mut dyn Embedder, index: &Index) -> Result<Vec<Vec<f32>>> {
    let sentences = ORDINARY.map(Pending::ordinary);
    let known = sentences
        .iter()
        .filter_map(|s| index.vector(embedder.model(), &s.key).transpose())
        .collect::<Result<Vec<_>>>()?;
    if known.len() == sentences.len() {
        return Ok(known);
    }
    let vectors = embedder.passages(&ORDINARY)?;
    if vectors.len() != sentences.len() {
        return Err(ArchiveError::SemanticUnavailable);
    }
    index.keep_vectors(embedder.model(), &sentences, &vectors)?;
    Ok(vectors)
}

fn center_of(
    index: &Index,
    model: &str,
    common: &Common,
    id: &str,
    heading: &[String],
) -> Result<Option<Vec<f32>>> {
    let mut parts = Vec::new();
    for mut embedded in index.vectors(model, Some(id))? {
        let wanted = heading.is_empty()
            || index
                .passage(embedded.passage)?
                .is_some_and(|p| p.heading == heading);
        if wanted {
            common.leave_out(embedded.japanese, &mut embedded.vector);
            parts.push(embedded.vector);
        }
    }
    Ok(center(&parts))
}

/// Ranks the archives together: what counts as the best kind of match is
/// decided over all of them.
fn matching_text(
    collections: &[&Collection],
    phrase: &String,
    words: &[String],
    accepted: &HashMap<Key, Doc>,
) -> Result<TextMatches> {
    let mut terms = vec![phrase.clone()];
    terms.extend(words.iter().cloned());
    let mut by_doc: BTreeMap<Key, Vec<Hit>> = BTreeMap::new();
    for (i, collection) in collections.iter().enumerate() {
        for hit in collection.index.matching(&terms)? {
            let key = (i, hit.doc.clone());
            if accepted.contains_key(&key) {
                by_doc.entry(key).or_default().push(hit);
            }
        }
    }
    // Only the strictest tier that matched is returned: ranking every
    // document that shares one word below a verbatim hit would bury the
    // passage the caller quoted under unrelated documents.
    let tier = |hits: &[Hit]| {
        if hits.iter().any(|h| h.norm.contains(phrase)) {
            Closeness::Phrase
        } else if !words.is_empty()
            && words
                .iter()
                .all(|w| hits.iter().any(|h| h.norm.contains(w.as_str())))
        {
            Closeness::Words
        } else {
            Closeness::SomeWords
        }
    };
    let best_tier = by_doc
        .values()
        .map(|hits| tier(hits))
        .max()
        .unwrap_or_default();
    let section_score = |hit: &Hit| {
        let phrase_hits = hit.norm.matches(phrase.as_str()).count() * 10;
        phrase_hits
            + words
                .iter()
                .filter(|w| hit.norm.contains(w.as_str()))
                .count()
    };
    let mut ranked: Vec<(usize, Key, Vec<Hit>)> = by_doc
        .into_iter()
        .filter(|(_, hits)| tier(hits) == best_tier)
        .filter_map(|(key, mut hits)| {
            hits.retain(|h| section_score(h) > 0);
            hits.sort_by_key(|h| std::cmp::Reverse(section_score(h)));
            let score = hits.first().map(section_score).unwrap_or(0)
                + hits.iter().map(section_score).sum::<usize>();
            (!hits.is_empty()).then_some((score, key, hits))
        })
        .collect();
    ranked.sort_by(|a, b| {
        let place = |key: &Key| (key.0, accepted[key].path.clone());
        b.0.cmp(&a.0).then_with(|| place(&a.1).cmp(&place(&b.1)))
    });
    Ok(TextMatches {
        docs: ranked
            .into_iter()
            .map(|(_, key, hits)| (key, hits))
            .collect(),
        closeness: best_tier,
    })
}

fn sharing_wording(
    collections: &[&Collection],
    sources: &[String],
    is_source: impl Fn(&Key) -> bool,
) -> Result<Vec<(Key, (f64, Hit))>> {
    let wording = text::Wording::of(sources);
    let mut best: HashMap<Key, (f64, Hit)> = HashMap::new();
    for (i, collection) in collections.iter().enumerate() {
        for hit in collection.index.all_sections()? {
            let key = (i, hit.doc.clone());
            if is_source(&key) {
                continue;
            }
            let score = wording.shared_with(&text::prose(&hit.original));
            if score >= SIMILARITY_THRESHOLD && best.get(&key).is_none_or(|(s, _)| score > *s) {
                best.insert(key, (score, hit));
            }
        }
    }
    let mut ranked: Vec<(Key, (f64, Hit))> = best.into_iter().collect();
    ranked.sort_by(|(a, (x, _)), (b, (y, _))| y.total_cmp(x).then_with(|| a.cmp(b)));
    Ok(ranked)
}

impl Archive {
    fn page(
        request: &Request,
        results: Vec<Value>,
        semantic: &str,
        collections: &[&Collection],
    ) -> Result<Value> {
        let limit = request.limit()?.unwrap_or(DEFAULT_LIMIT);
        let offset = request.cursor()?;
        let more = results.len() > offset + limit;
        let page: Vec<Value> = results.into_iter().skip(offset).take(limit).collect();
        // The others were scanned for this command.
        let last_scan = collections[0].index.last_scan()?.map(rfc3339);
        Ok(json!({
            "results": page,
            "more": more,
            "cursor": more.then(|| (offset + limit).to_string()),
            "sources": { "text": "available", "semantic": semantic },
            "last_scan": last_scan,
        }))
    }

    fn semantic_source(&self, collections: &[&Collection]) -> Result<&'static str> {
        match &self.embedder {
            None => Ok("unavailable"),
            Some(embedder) => coverage(&**embedder.borrow(), collections),
        }
    }

    pub(super) fn embed(&mut self, request: &Request) -> Result<Value> {
        let limit = request.limit()?.unwrap_or(usize::MAX);
        self.references.open(None)?;
        let collections = self.collections();
        let embedder = self
            .embedder
            .as_ref()
            .ok_or(ArchiveError::SemanticUnavailable)?;
        let mut embedder = embedder.borrow_mut();
        let (mut embedded, mut remaining) = (0, 0);
        for collection in collections {
            let index = &collection.index;
            embedded += embed_pending(&mut **embedder, index, None, limit - embedded)?;
            index.forget_unused_vectors()?;
            remaining += index.pending(embedder.model())?;
        }
        let mut response = json!({ "embedded": embedded, "remaining": remaining });
        self.report_unreadable(None, &mut response);
        Ok(response)
    }

    /// The documents closest in meaning, each once, and how much of the
    /// archives was covered.
    fn near(
        &self,
        collections: &[&Collection],
        cue: &Cue<'_>,
        accepts: impl Fn(&Key) -> bool,
    ) -> Result<(Vec<Near>, &'static str)> {
        let embedder = self
            .embedder
            .as_ref()
            .ok_or(ArchiveError::SemanticUnavailable)?;
        let embedder = &mut **embedder.borrow_mut();
        for collection in collections {
            let pending = collection.index.pending(embedder.model())?;
            if (1..=CATCH_UP).contains(&pending) {
                embed_pending(embedder, &collection.index, None, CATCH_UP)?;
                collection.index.forget_unused_vectors()?;
            }
        }
        if let Cue::Document { collection, id, .. } = cue {
            embed_pending(embedder, &collection.index, Some(id), usize::MAX)?;
        }
        let ordinary = ordinary(embedder, &self.own.index)?;
        let threshold = embedder.threshold();
        let mut vectors = Vec::new();
        for (i, collection) in collections.iter().enumerate() {
            let embedded = collection.index.vectors(embedder.model(), None)?;
            vectors.extend(embedded.into_iter().map(|v| ((i, v.doc.clone()), v)));
        }
        let common = Common::of(
            &ordinary,
            vectors
                .iter()
                .map(|(_, v)| (v.japanese, v.vector.as_slice())),
        );
        for (_, embedded) in &mut vectors {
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
            Cue::Document {
                collection,
                id,
                heading,
            } => center_of(&collection.index, embedder.model(), &common, id, heading)?,
        };
        let mut best: HashMap<&Key, (f32, i64)> = HashMap::new();
        for (wanted, (key, embedded)) in wanted
            .iter()
            .flat_map(|w| vectors.iter().map(move |v| (w, v)))
        {
            let likeness = likeness(wanted, &embedded.vector);
            let closer = best.get(key).is_none_or(|(known, _)| likeness > *known);
            if likeness >= threshold && closer && accepts(key) {
                best.insert(key, (likeness, embedded.passage));
            }
        }
        let mut best: Vec<(&Key, (f32, i64))> = best.into_iter().collect();
        best.sort_by(|(a, x), (b, y)| {
            y.0.total_cmp(&x.0)
                .then_with(|| (a.0, x.1).cmp(&(b.0, y.1)))
        });
        let mut near = Vec::new();
        for (key, (_, passage)) in best {
            if let Some(passage) = collections[key.0].index.passage(passage)? {
                near.push(Near {
                    key: key.clone(),
                    passage,
                });
            }
        }
        Ok((near, coverage(embedder, collections)?))
    }

    /// Semantic matches when the mode asks for them. An ordinary lookup goes
    /// on without them when the model cannot be used.
    fn near_if_wanted(
        &self,
        collections: &[&Collection],
        mode: Mode,
        cue: &Cue<'_>,
        accepts: impl Fn(&Key) -> bool,
    ) -> Result<(Vec<Near>, &'static str)> {
        if mode == Mode::Text {
            return Ok((Vec::new(), self.semantic_source(collections)?));
        }
        match self.near(collections, cue, accepts) {
            Err(ArchiveError::SemanticUnavailable) if mode == Mode::Both => {
                Ok((Vec::new(), "unavailable"))
            }
            found => found,
        }
    }

    pub(super) fn search(&mut self, request: &Request) -> Result<Value> {
        let mode = mode(request)?;
        if mode == Mode::Semantic && self.embedder.is_none() {
            return Err(ArchiveError::SemanticUnavailable);
        }
        self.references.open(None)?;
        let mut response = self.search_in(request, mode, &self.collections())?;
        self.report_unreadable(None, &mut response);
        Ok(response)
    }

    fn search_in(
        &self,
        request: &Request,
        mode: Mode,
        collections: &[&Collection],
    ) -> Result<Value> {
        let filters = Filters::parse(request.0.get("filters"))?;
        let mut accepted: HashMap<Key, Doc> = HashMap::new();
        for (i, collection) in collections.iter().enumerate() {
            let vocabulary = collection.vocabulary_now()?;
            for doc in collection.index.docs()? {
                let classification = collection.classification(&doc, &vocabulary)?;
                if filters.accepts(&doc, &classification, &vocabulary) {
                    accepted.insert((i, doc.id.clone()), doc);
                }
            }
        }
        let query = request.str("query")?.unwrap_or_default();
        let phrase = normalize(query)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if phrase.is_empty() {
            let mut docs: Vec<(&Key, &Doc)> = accepted.iter().collect();
            docs.sort_by_key(|(key, doc)| (key.0, &doc.path));
            let results = docs
                .into_iter()
                .map(|(key, doc)| {
                    let collection = collections[key.0];
                    collection.marked(json!({
                        "reference": doc.id,
                        "relative_path": doc.path,
                        "title": doc.title,
                        "changed": collection.file_changed(doc),
                        "passages": [],
                        "more_passages": false,
                        "reasons": [{ "source": "filter" }],
                    }))
                })
                .collect();
            let semantic = self.semantic_source(collections)?;
            return Self::page(request, results, semantic, collections);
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
            Mode::Both | Mode::Text => matching_text(collections, &phrase, &words, &accepted)?,
        };
        let (near, semantic) =
            self.near_if_wanted(collections, mode, &Cue::Query(query), |key| {
                accepted.contains_key(key)
            })?;
        let text: Vec<Key> = by_text.docs.iter().map(|(key, _)| key.clone()).collect();
        let meaning: Vec<Key> = near.iter().map(|n| n.key.clone()).collect();
        // Sharing a few words with a question says less than answering it.
        let closeness = by_text.closeness;
        let loose = closeness == Closeness::SomeWords;
        let order = if loose {
            fuse(&meaning, &text)
        } else {
            fuse(&text, &meaning)
        };
        let mut hits: HashMap<Key, Vec<Hit>> = by_text.docs.into_iter().collect();
        let near: HashMap<&Key, &Near> = near.iter().map(|n| (&n.key, n)).collect();
        let mut results = Vec::new();
        for key in order {
            let (collection, doc) = (collections[key.0], &accepted[&key]);
            let hits = hits.remove(&key).unwrap_or_default();
            let mut passages: Vec<Value> = hits
                .iter()
                .take(PASSAGES_PER_RESULT)
                .map(|h| passage(h, &needles))
                .collect();
            if let Some(near) = near.get(&key) {
                let passage = near_passage(near);
                let shown = passages.iter().any(|p| p["heading"] == passage["heading"]);
                if !shown && passages.len() < PASSAGES_PER_RESULT {
                    passages.push(passage);
                }
            }
            let mut reasons = reasons(!hits.is_empty(), near.contains_key(&key));
            if !hits.is_empty() {
                reasons[0]["match"] = json!(closeness.name());
            }
            results.push(collection.marked(json!({
                "reference": doc.id,
                "relative_path": doc.path,
                "title": doc.title,
                "changed": collection.file_changed(doc),
                "passages": passages,
                "more_passages": hits.len() > PASSAGES_PER_RESULT,
                "reasons": reasons,
            })));
        }
        let unanswered = results.is_empty() || loose;
        let mut response = Self::page(request, results, semantic, collections)?;
        if unanswered && mode == Mode::Both && semantic == "unavailable" {
            response["hint"] = json!(WITHOUT_MEANING);
        }
        Ok(response)
    }

    pub(super) fn similar(&mut self, request: &Request) -> Result<Value> {
        let mode = mode(request)?;
        if mode == Mode::Semantic && self.embedder.is_none() {
            return Err(ArchiveError::SemanticUnavailable);
        }
        self.references.open(None)?;
        let (start, request) = self.start(request)?;
        let start = self.collection(start.as_deref())?;
        let mut response = self.similar_in(&request, mode, start, &self.collections())?;
        self.report_unreadable(None, &mut response);
        Ok(response)
    }

    /// What resembles a document or a quote. `start` is the archive of the
    /// document, which need not be among those looked through.
    fn similar_in(
        &self,
        request: &Request,
        mode: Mode,
        start: &Collection,
        collections: &[&Collection],
    ) -> Result<Value> {
        let quote = request.str("quote")?;
        let heading = strings(request.0.get("heading"), "heading")?;
        let (source_id, sources): (Option<String>, Vec<String>) = match quote {
            Some(quote) => (
                request
                    .str("reference")?
                    .map(|id| start.followed(id))
                    .transpose()?,
                vec![quote.to_string()],
            ),
            None => {
                let doc = start.resolve(request)?;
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
        let same_record = |key: &Key| collections[key.0].record == start.record;
        let is_source = |key: &Key| source_id.as_ref() == Some(&key.1) && same_record(key);
        let by_text = match mode {
            Mode::Semantic => Vec::new(),
            Mode::Both | Mode::Text => sharing_wording(collections, &sources, is_source)?,
        };
        let cue = match (quote, &source_id) {
            (None, Some(id)) => Cue::Document {
                collection: start,
                id,
                heading: &heading,
            },
            (quote, _) => Cue::Quote(quote.unwrap_or_default()),
        };
        let (near, semantic) =
            self.near_if_wanted(collections, mode, &cue, |key| !is_source(key))?;
        let order = fuse(
            &by_text
                .iter()
                .map(|(key, _)| key.clone())
                .collect::<Vec<_>>(),
            &near.iter().map(|n| n.key.clone()).collect::<Vec<_>>(),
        );
        let by_text: HashMap<Key, (f64, Hit)> = by_text.into_iter().collect();
        let near: HashMap<&Key, &Near> = near.iter().map(|n| (&n.key, n)).collect();
        let mut results = Vec::new();
        for key in order {
            let collection = collections[key.0];
            let Some(doc) = collection.index.doc(&key.1)? else {
                continue;
            };
            // Nobody decides about a pair whose documents belong to two
            // archives.
            let rejected = match &source_id {
                Some(source) if same_record(&key) => {
                    collection.store.pair(source, &key.1)? == Some(PairState::Rejected)
                }
                _ => false,
            };
            let (wording, near) = (by_text.get(&key), near.get(&key));
            let passage = match (wording, near) {
                (Some((_, hit)), _) => passage(hit, &[]),
                (None, Some(near)) => near_passage(near),
                (None, None) => continue,
            };
            let score = wording.map_or(0.0, |(score, _)| *score);
            results.push(collection.marked(json!({
                "reference": doc.id,
                "relative_path": doc.path,
                "title": doc.title,
                "changed": collection.file_changed(&doc),
                "score": (score * 1000.0).round() / 1000.0,
                "passages": [passage],
                "rejected": rejected,
                "reasons": reasons(wording.is_some(), near.is_some()),
            })));
        }
        Self::page(request, results, semantic, collections)
    }

    pub(super) fn status(&mut self) -> Result<Value> {
        self.references.open(None)?;
        let state = |collection: &Collection| -> Result<Value> {
            Ok(collection.marked(json!({
                "archive_dir": collection.root().to_string_lossy(),
                "index_dir": collection.index_dir.to_string_lossy(),
                "documents": collection.index.count()?,
                "last_scan": collection.index.last_scan()?.map(rfc3339),
                "coverage": {
                    "text": "complete",
                    "semantic": match self.semantic_source(&[collection])? {
                        "available" => "complete",
                        other => other,
                    },
                },
            })))
        };
        let collections = self.collections();
        let mut response = state(collections[0])?;
        response["retry_period_days"] = json!(RETRY_PERIOD_DAYS);
        let others = collections[1..]
            .iter()
            .map(|collection| state(collection))
            .collect::<Result<Vec<_>>>()?;
        if !others.is_empty() {
            response["records"] = json!(others);
        }
        self.report_unreadable(None, &mut response);
        Ok(response)
    }
}
