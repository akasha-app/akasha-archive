use super::fixture::*;
use akasha_archive::{Archive, ArchiveError, Embedder};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;

/// What each sense of the invented model is called in the texts.
const SENSES: [&[&str]; 4] = [
    &["night vision", "dim lamp", "暗順応", "dark adaptation"],
    &["frost", "freezing", "霜"],
    &["bread", "loaf"],
    &["traffic", "crossing"],
];

#[derive(Default)]
struct Log {
    passages: Vec<String>,
    broken: bool,
    /// What another process does while the query is embedded.
    meanwhile: Option<Box<dyn FnOnce()>>,
}

struct Senses {
    model: &'static str,
    log: Rc<RefCell<Log>>,
}

impl Senses {
    fn vector(&self, text: &str) -> Result<Vec<f32>, ArchiveError> {
        if self.log.borrow().broken {
            return Err(ArchiveError::SemanticUnavailable);
        }
        let text = text.to_lowercase();
        let mut v: Vec<f32> = SENSES
            .iter()
            .map(|words| f32::from(u8::from(words.iter().any(|w| text.contains(w)))))
            .collect();
        v.push(0.1);
        let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        Ok(v.into_iter().map(|x| x / norm).collect())
    }
}

impl Embedder for Senses {
    fn model(&self) -> &str {
        self.model
    }

    fn threshold(&self) -> f32 {
        0.5
    }

    fn passages(&mut self, texts: &[&str]) -> Result<Vec<Vec<f32>>, ArchiveError> {
        let vectors = texts.iter().map(|t| self.vector(t)).collect();
        // Archive also asks for the vectors of ordinary sentences, which
        // have no heading above them.
        let passages = texts.iter().filter(|t| t.contains('\n'));
        let passages = passages.map(|t| t.to_string());
        self.log.borrow_mut().passages.extend(passages);
        vectors
    }

    fn query(&mut self, text: &str) -> Result<Vec<f32>, ArchiveError> {
        if let Some(meanwhile) = self.log.borrow_mut().meanwhile.take() {
            meanwhile();
        }
        self.vector(text)
    }
}

fn with_model(model: &'static str) -> (Fixture, Rc<RefCell<Log>>) {
    let mut f = Fixture::new();
    let log = install(&mut f, model);
    (f, log)
}

fn install(f: &mut Fixture, model: &'static str) -> Rc<RefCell<Log>> {
    let log = Rc::new(RefCell::new(Log::default()));
    let embedder = Senses {
        model,
        log: log.clone(),
    };
    f.archive =
        Archive::open_with(Fixture::paths_in(f.dir.path()), Some(Box::new(embedder))).unwrap();
    log
}

fn guide(f: &mut Fixture) -> Value {
    f.save(
        "guide",
        "# Field guide\n\n## Warmth\n\nWrap the eyepiece.\n\n## Light\n\nUse a dim lamp after dusk.\n",
        json!({ "kind": "guide" }),
    )
}

fn fill(f: &mut Fixture, count: usize) {
    for i in 0..count {
        f.save(
            &format!("fill{i}"),
            &format!("# Loaf {i}\n\nThe bread rose.\n"),
            json!({ "kind": "recipe" }),
        );
    }
}

#[test]
fn a_question_finds_a_passage_that_shares_none_of_its_words() {
    let (mut f, _) = with_model("senses");
    let guide = guide(&mut f);
    fill(&mut f, 1);
    let found = f.ok("search", json!({ "query": "preserving night vision" }));
    assert_eq!(references(&found)[0], guide["reference"]);
    let first = &found["results"][0];
    assert_eq!(first["reasons"], json!([{ "source": "semantic" }]));
    assert_eq!(
        first["passages"][0]["heading"],
        json!(["Field guide", "Light"])
    );
    assert_eq!(
        first["passages"][0]["excerpt"],
        "Use a dim lamp after dusk."
    );
    assert_eq!(found["sources"]["semantic"], "available");
}

#[test]
fn a_passage_written_in_another_language_is_found() {
    let (mut f, _) = with_model("senses");
    let saved = f.save("j", "# 観測会\n\n暗順応を保つ。\n", json!({}));
    let found = f.ok("search", json!({ "query": "night vision" }));
    assert_eq!(
        references(&found),
        vec![saved["reference"].as_str().unwrap()]
    );
}

#[test]
fn a_verbatim_match_leads_and_says_both_sources_found_it() {
    let (mut f, _) = with_model("senses");
    let guide = guide(&mut f);
    let quoting = f.save(
        "q",
        "# Letter\n\nShe asked about night vision twice.\n",
        json!({}),
    );
    let found = f.ok("search", json!({ "query": "night vision" }));
    assert_eq!(
        references(&found),
        vec![
            quoting["reference"].as_str().unwrap(),
            guide["reference"].as_str().unwrap()
        ]
    );
    assert_eq!(
        found["results"][0]["reasons"],
        json!([{ "source": "text" }, { "source": "semantic" }])
    );
}

#[test]
fn an_answer_comes_before_a_document_that_only_shares_some_words() {
    let (mut f, _) = with_model("senses");
    let guide = guide(&mut f);
    let preserving = f.save("p", "# Jam\n\nPreserving plums.\n", json!({}));
    let found = f.ok("search", json!({ "query": "preserving night vision" }));
    assert_eq!(
        references(&found),
        vec![
            guide["reference"].as_str().unwrap(),
            preserving["reference"].as_str().unwrap()
        ]
    );
}

#[test]
fn a_passage_with_another_meaning_is_not_a_semantic_match() {
    let (mut f, _) = with_model("senses");
    fill(&mut f, 3);
    let found = f.ok("search", json!({ "query": "night vision" }));
    assert!(references(&found).is_empty());
}

#[test]
fn a_restricted_lookup_returns_only_semantic_matches() {
    let (mut f, _) = with_model("senses");
    let guide = guide(&mut f);
    f.save("t", "# Note\n\nThe word dusk again.\n", json!({}));
    let found = f.ok(
        "search",
        json!({ "query": "dark adaptation at dusk", "mode": "semantic" }),
    );
    assert_eq!(
        references(&found),
        vec![guide["reference"].as_str().unwrap()]
    );
    assert_eq!(
        found["results"][0]["reasons"],
        json!([{ "source": "semantic" }])
    );
}

#[test]
fn a_lookup_restricted_to_text_ignores_meaning() {
    let (mut f, log) = with_model("senses");
    guide(&mut f);
    let found = f.ok("search", json!({ "query": "night vision", "mode": "text" }));
    assert!(references(&found).is_empty());
    assert!(log.borrow().passages.is_empty());
}

#[test]
fn an_unknown_mode_is_malformed() {
    let mut f = Fixture::new();
    for op in ["search", "similar"] {
        assert_eq!(
            f.error_code(op, json!({ "query": "x", "quote": "x", "mode": "exact" })),
            "malformed_request"
        );
    }
}

#[test]
fn a_selective_filter_does_not_hide_a_semantic_match() {
    let (mut f, _) = with_model("senses");
    for i in 0..60 {
        f.save(
            &format!("n{i}"),
            &format!("# Note {i}\n\nA dim lamp.\n"),
            json!({ "kind": "memo" }),
        );
    }
    let guide = guide(&mut f);
    f.ok("embed", json!({}));
    let found = f.ok(
        "search",
        json!({ "query": "night vision", "filters": { "kind": "guide" } }),
    );
    assert_eq!(
        references(&found),
        vec![guide["reference"].as_str().unwrap()]
    );
}

#[test]
fn a_saved_document_is_found_by_meaning_without_another_call() {
    let (mut f, _) = with_model("senses");
    f.ok("search", json!({ "query": "night vision" }));
    let guide = guide(&mut f);
    let found = f.ok("search", json!({ "query": "night vision" }));
    assert_eq!(
        references(&found),
        vec![guide["reference"].as_str().unwrap()]
    );
}

#[test]
fn an_edited_section_stops_matching_its_old_meaning_after_a_refresh() {
    let (mut f, _) = with_model("senses");
    let guide = guide(&mut f);
    f.ok("search", json!({ "query": "night vision" }));
    let path = guide["path"].as_str().unwrap();
    let text = std::fs::read_to_string(path).unwrap();
    std::fs::write(path, text.replace("dim lamp", "warm loaf")).unwrap();
    f.ok("refresh", json!({}));
    let found = f.ok("search", json!({ "query": "night vision" }));
    assert!(references(&found).is_empty());
    let found = f.ok("search", json!({ "query": "bread" }));
    assert_eq!(
        references(&found),
        vec![guide["reference"].as_str().unwrap()]
    );
}

#[test]
fn unchanged_passages_are_embedded_once() {
    let (mut f, log) = with_model("senses");
    guide(&mut f);
    f.ok("embed", json!({}));
    let first = log.borrow().passages.len();
    f.ok("embed", json!({}));
    f.ok("search", json!({ "query": "night vision" }));
    assert_eq!(log.borrow().passages.len(), first);
}

#[test]
fn a_large_backlog_waits_for_embed_and_the_lookup_says_so() {
    let (mut f, log) = with_model("senses");
    let guide = guide(&mut f);
    fill(&mut f, 100);
    let found = f.ok("search", json!({ "query": "eyepiece" }));
    assert_eq!(
        references(&found),
        vec![guide["reference"].as_str().unwrap()]
    );
    assert_eq!(found["sources"]["semantic"], "partial");
    assert!(log.borrow().passages.is_empty());
    assert_eq!(f.ok("status", json!({}))["coverage"]["semantic"], "partial");
    let some = f.ok("embed", json!({ "limit": 30 }));
    assert_eq!(some["embedded"], 30);
    let rest = f.ok("embed", json!({}));
    assert_eq!(rest["embedded"], some["remaining"]);
    assert_eq!(rest["remaining"], 0);
    assert_eq!(
        f.ok("status", json!({}))["coverage"]["semantic"],
        "complete"
    );
    let found = f.ok("search", json!({ "query": "night vision" }));
    assert_eq!(
        references(&found),
        vec![guide["reference"].as_str().unwrap()]
    );
    assert_eq!(found["sources"]["semantic"], "available");
}

#[test]
fn a_model_that_stops_working_leaves_text_search() {
    let (mut f, log) = with_model("senses");
    let guide = guide(&mut f);
    f.ok("embed", json!({}));
    log.borrow_mut().broken = true;
    let found = f.ok("search", json!({ "query": "eyepiece" }));
    assert_eq!(
        references(&found),
        vec![guide["reference"].as_str().unwrap()]
    );
    assert_eq!(found["sources"]["semantic"], "unavailable");
    f.ok("similar", json!({ "quote": "Wrap the eyepiece." }));
    for op in ["search", "similar"] {
        assert_eq!(
            f.error_code(
                op,
                json!({ "query": "x", "quote": "x", "mode": "semantic" })
            ),
            "semantic_unavailable"
        );
    }
    f.save("after", "# After\n\nSaved anyway.\n", json!({}));
    assert_eq!(f.error_code("embed", json!({})), "semantic_unavailable");
}

#[test]
fn embedding_without_a_model_is_unavailable() {
    let mut f = Fixture::new();
    assert_eq!(f.error_code("embed", json!({})), "semantic_unavailable");
}

#[test]
fn another_model_never_matches_through_the_vectors_of_the_first() {
    let (mut f, _) = with_model("first");
    guide(&mut f);
    fill(&mut f, 100);
    f.ok("embed", json!({}));
    install(&mut f, "second");
    let found = f.ok("search", json!({ "query": "night vision" }));
    assert!(references(&found).is_empty());
    assert_eq!(found["sources"]["semantic"], "partial");
}

#[test]
fn losing_the_vectors_changes_no_file_and_no_choice() {
    let (mut f, _) = with_model("senses");
    let guide = guide(&mut f);
    f.ok(
        "classify",
        json!({ "reference": guide["reference"], "set": { "topics": ["Star Club"] } }),
    );
    f.ok("embed", json!({}));
    let before = f.read_file(&guide);
    let classified = f.ok("read", json!({ "reference": guide["reference"] }));
    let mut f = f.lose_index();
    assert_eq!(f.read_file(&guide), before);
    assert_eq!(
        f.ok("read", json!({ "reference": guide["reference"] })),
        classified
    );
}

#[test]
fn similar_finds_a_document_about_the_same_thing_in_other_words() {
    let (mut f, _) = with_model("senses");
    let guide = guide(&mut f);
    fill(&mut f, 2);
    let note = f.save("n", "# Note\n\nOn night vision.\n", json!({}));
    let found = f.ok("similar", json!({ "reference": note["reference"] }));
    assert_eq!(
        references(&found),
        vec![guide["reference"].as_str().unwrap()]
    );
    let hit = &found["results"][0];
    assert_eq!(hit["reasons"], json!([{ "source": "semantic" }]));
    assert_eq!(
        hit["passages"][0]["heading"],
        json!(["Field guide", "Light"])
    );
    let quoted = f.ok(
        "similar",
        json!({ "quote": "dark adaptation", "reference": note["reference"], "mode": "semantic" }),
    );
    assert_eq!(
        references(&quoted),
        vec![guide["reference"].as_str().unwrap()]
    );
}

#[test]
fn similar_can_start_from_one_section() {
    let (mut f, _) = with_model("senses");
    let source = f.save(
        "s",
        "# Evening\n\n## Cold\n\nFreezing again.\n\n## Food\n\nA loaf.\n",
        json!({}),
    );
    let frost = f.save("f", "# Morning\n\n霜 on the grass.\n", json!({}));
    fill(&mut f, 1);
    let found = f.ok(
        "similar",
        json!({ "reference": source["reference"], "heading": ["Evening", "Cold"], "mode": "semantic" }),
    );
    assert_eq!(
        references(&found),
        vec![frost["reference"].as_str().unwrap()]
    );
}

#[test]
fn a_rejected_pair_stays_marked_when_only_the_meaning_matches() {
    let (mut f, _) = with_model("senses");
    let guide = guide(&mut f);
    let note = f.save("n", "# Note\n\nOn night vision.\n", json!({}));
    f.ok(
        "decide",
        json!({ "pair": [note["reference"], guide["reference"]], "verdict": "reject" }),
    );
    let found = f.ok("similar", json!({ "reference": note["reference"] }));
    assert_eq!(found["results"][0]["rejected"], true);
}

#[test]
fn a_semantic_match_changes_no_classification_and_no_relationship() {
    let (mut f, _) = with_model("senses");
    guide(&mut f);
    let note = f.save("n", "# Note\n\nOn night vision.\n", json!({}));
    let read = f.ok("read", json!({ "reference": note["reference"] }));
    let related = f.ok("related", json!({ "reference": note["reference"] }));
    f.ok("similar", json!({ "reference": note["reference"] }));
    f.ok("search", json!({ "query": "night vision" }));
    assert_eq!(
        f.ok("read", json!({ "reference": note["reference"] })),
        read
    );
    assert_eq!(
        f.ok("related", json!({ "reference": note["reference"] })),
        related
    );
}

#[test]
fn a_long_section_is_embedded_in_parts_and_shows_the_part_that_matched() {
    let (mut f, log) = with_model("senses");
    let filler = "The committee met and wrote down what it had decided.\n\n".repeat(60);
    let saved = f.save(
        "long",
        &format!("# Minutes\n\n{filler}Use a dim lamp after dusk.\n"),
        json!({}),
    );
    let found = f.ok("search", json!({ "query": "night vision" }));
    assert_eq!(
        references(&found),
        vec![saved["reference"].as_str().unwrap()]
    );
    assert!(log.borrow().passages.len() > 1);
    assert!(
        log.borrow()
            .passages
            .iter()
            .all(|p| p.starts_with("Minutes\n") && p.chars().count() < 1000)
    );
}

#[test]
fn purging_a_document_erases_its_vectors() {
    let (mut f, _) = with_model("senses");
    let guide = guide(&mut f);
    f.ok("embed", json!({}));
    let index = std::path::PathBuf::from(f.ok("status", json!({}))["index_dir"].as_str().unwrap())
        .join("index.sqlite3");
    let vectors = || -> i64 {
        rusqlite::Connection::open(&index)
            .unwrap()
            .query_row("SELECT count(*) FROM vectors", [], |row| row.get(0))
            .unwrap()
    };
    assert!(vectors() > 0);
    f.ok(
        "remove",
        json!({ "reference": guide["reference"], "version": guide["version"] }),
    );
    f.ok("purge", json!({ "references": [guide["reference"]] }));
    assert_eq!(vectors(), 0);
}

#[test]
fn a_document_removed_during_a_lookup_is_left_out_of_it() {
    let (mut f, log) = with_model("senses");
    let guide = guide(&mut f);
    let frost = f.save("f", "# Scarf\n\nA night of dark adaptation.\n", json!({}));
    f.ok("search", json!({ "query": "night vision" }));
    let paths = Fixture::paths_in(f.dir.path());
    let gone = guide.clone();
    log.borrow_mut().meanwhile = Some(Box::new(move || {
        let mut other = Archive::open(paths).unwrap();
        let removed = other.handle(
            "remove",
            json!({ "reference": gone["reference"], "version": gone["version"] }),
        );
        assert_eq!(removed["removed"], true);
        other.handle(
            "save",
            json!({ "key": "o", "text": "# Other\n\nUnrelated words.\n" }),
        );
    }));
    let found = f.ok("search", json!({ "query": "night vision" }));
    assert_eq!(
        references(&found),
        vec![frost["reference"].as_str().unwrap()]
    );
    assert!(!found.to_string().contains("Unrelated"));
}

/// Lets the fixture read the archive of another one, with a model that logs
/// what it is asked.
fn reading(home: &Fixture) -> (Fixture, Rc<RefCell<Log>>) {
    let mut work = Fixture::new();
    read_from(&work, Some(home));
    let log = install(&mut work, "senses");
    (work, log)
}

fn read_from(work: &Fixture, home: Option<&Fixture>) {
    let read = match home {
        Some(home) => json!({ "home": { "archive": home.root() } }),
        None => json!({}),
    };
    let settings = json!({ "version": 1, "name": "work", "read": read });
    let path = work.dir.path().join("data/records.json");
    std::fs::write(path, settings.to_string()).unwrap();
}

/// The vectors of passages in every index below a folder.
fn vectors_below(dir: &std::path::Path) -> i64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let count = |path: std::path::PathBuf| {
        if path.is_dir() {
            return vectors_below(&path);
        }
        if path.file_name() != Some("index.sqlite3".as_ref()) {
            return 0;
        }
        rusqlite::Connection::open(path)
            .unwrap()
            .query_row(
                "SELECT count(*) FROM vectors WHERE key NOT GLOB 'ordinary-*'",
                [],
                |row| row.get(0),
            )
            .unwrap()
    };
    entries.flatten().map(|e| count(e.path())).sum()
}

#[test]
fn meaning_ranks_the_passages_of_both_archives_and_keeps_their_vectors_apart() {
    let mut home = Fixture::new();
    let theirs = guide(&mut home);
    let (mut work, _) = reading(&home);
    fill(&mut work, 2);
    let found = work.ok("search", json!({ "query": "preserving night vision" }));
    let first = &found["results"][0];
    assert_eq!(first["reference"], theirs["reference"]);
    assert_eq!(first["record"], "home");
    assert_eq!(first["reasons"], json!([{ "source": "semantic" }]));
    assert_eq!(found["sources"]["semantic"], "available");
    let data = work.dir.path().join("data");
    assert_eq!(vectors_below(&data.join("archive-index")), 2);
    assert_eq!(vectors_below(&data.join("archive-records")), 2);
    let own = work.ok(
        "search",
        json!({ "query": "preserving night vision", "record": "work" }),
    );
    assert!(references(&own).iter().all(|id| *id != theirs["reference"]));
}

#[test]
fn meaning_compares_a_document_with_the_other_archive_in_both_directions() {
    let mut home = Fixture::new();
    let theirs = home.save("h", "# Eyes\n\nDark adaptation takes time.\n", json!({}));
    home.save("l", "# Loaf\n\nThe bread rose.\n", json!({}));
    let (mut work, _) = reading(&home);
    let own = work.save("w", "# 夜\n\n暗順応を保つ。\n", json!({}));
    let cited = format!("home/archive:{}", theirs["reference"].as_str().unwrap());
    let similar = |work: &mut Fixture, request: Value| {
        let mut request = request;
        request["mode"] = json!("semantic");
        references(&work.ok("similar", request))
    };
    let from_own = json!({ "reference": own["reference"] });
    assert_eq!(similar(&mut work, from_own), [theirs["reference"].clone()]);
    let restricted = json!({ "reference": cited, "record": "work" });
    for request in [json!({ "reference": cited }), restricted] {
        assert_eq!(similar(&mut work, request), [own["reference"].clone()]);
    }
}

#[test]
fn embed_reads_the_other_archive_once_and_forgets_what_is_removed_there() {
    let mut home = Fixture::new();
    fill(&mut home, 70);
    let (mut work, log) = reading(&home);
    let found = work.ok("search", json!({ "query": "loaf" }));
    assert_eq!(found["sources"]["semantic"], "partial");
    assert_eq!(
        work.ok("embed", json!({ "limit": 30 })),
        json!({ "embedded": 30, "remaining": 40 })
    );
    assert_eq!(
        work.ok("embed", json!({ "record": "home" })),
        json!({ "embedded": 40, "remaining": 0 })
    );
    assert_eq!(log.borrow().passages.len(), 70);
    let records = work.dir.path().join("data/archive-records");
    assert_eq!(vectors_below(&records), 70);
    std::fs::remove_file(home.root().join("Inbox/Loaf 1.md")).unwrap();
    let log = install(&mut work, "senses");
    work.ok("search", json!({ "query": "loaf" }));
    assert_eq!(vectors_below(&records), 69);
    assert_eq!(log.borrow().passages, Vec::<String>::new());
    read_from(&work, None);
    // While the archive opened before still reads the index, Windows does not
    // let the next one delete it, and the one after that has to.
    install(&mut work, "senses");
    install(&mut work, "senses");
    assert!(std::fs::read_dir(&records).is_ok_and(|mut entries| entries.next().is_none()));
}
