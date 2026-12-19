//! A secretary reads the archive of another one and never changes it.
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// One secretary: a data root and an archive of its own.
struct Secretary {
    data: PathBuf,
    archive: PathBuf,
}

impl Secretary {
    fn in_dir(dir: &Path, name: &str) -> Self {
        Self {
            data: dir.join(name),
            archive: dir.join("shared").join(name),
        }
    }

    fn stream(&self, args: &[&str], input: &str) -> Vec<Value> {
        let mut child = Command::new(env!("CARGO_BIN_EXE_akasha-archive"))
            .args(args)
            .env("AKASHA_DATA", &self.data)
            .env("AKASHA_ARCHIVE", &self.archive)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        // A command that fails at once does not read its input.
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        let output = child.wait_with_output().unwrap();
        String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn ask(&self, op: &str, request: Value) -> Value {
        self.stream(&[op], &request.to_string())[0].clone()
    }

    fn ok(&self, op: &str, request: Value) -> Value {
        let answer = self.ask(op, request.clone());
        assert!(answer.get("error").is_none(), "{op} {request}: {answer}");
        answer
    }

    fn code(&self, op: &str, request: Value) -> Value {
        self.ask(op, request)["error"]["code"].clone()
    }

    /// Saves a document and returns its reference.
    fn save(&self, path: &str, text: &str) -> String {
        self.ok(
            "save",
            json!({ "key": path, "destination": path, "text": text }),
        )["reference"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn reads(&self, settings: Value) {
        fs::create_dir_all(&self.data).unwrap();
        fs::write(self.data.join("records.json"), settings.to_string()).unwrap();
    }
}

/// `work`, which may read the archive of `home`.
struct Pair {
    dir: tempfile::TempDir,
    home: Secretary,
    work: Secretary,
}

fn pair() -> Pair {
    let dir = tempfile::tempdir().unwrap();
    let home = Secretary::in_dir(dir.path(), "home");
    let work = Secretary::in_dir(dir.path(), "work");
    home.ok("status", json!({}));
    work.reads(one_record(&home.archive));
    Pair { dir, home, work }
}

fn one_record(folder: &Path) -> Value {
    json!({ "version": 1, "name": "work", "read": { "home": { "archive": folder } } })
}

/// The record, if any, and the path of every entry.
fn paths(entries: &Value) -> Vec<String> {
    entries
        .as_array()
        .unwrap_or_else(|| panic!("{entries}"))
        .iter()
        .map(|entry| {
            let path = entry["relative_path"].as_str().unwrap();
            match entry.get("record") {
                Some(record) => format!("{}:{path}", record.as_str().unwrap()),
                None => path.to_string(),
            }
        })
        .collect()
}

fn found(secretary: &Secretary, request: Value) -> Vec<String> {
    paths(&secretary.ok("search", request)["results"])
}

/// Every folder and file below `dir`, hidden ones included, with its content
/// and the time it was last changed.
fn files(dir: &Path) -> BTreeMap<PathBuf, (Vec<u8>, std::time::SystemTime)> {
    let mut all = BTreeMap::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return all;
    };
    for path in entries.flatten().map(|e| e.path()) {
        let content = if path.is_dir() {
            all.extend(files(&path));
            Vec::new()
        } else {
            fs::read(&path).unwrap()
        };
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        all.insert(path, (content, modified));
    }
    all
}

fn holds(dir: &Path, text: &str) -> bool {
    files(dir)
        .values()
        .any(|(bytes, _)| bytes.windows(text.len()).any(|w| w == text.as_bytes()))
}

#[test]
fn search_ranks_the_documents_of_both_archives_in_one_list() {
    let p = pair();
    p.home.save(
        "Frost.md",
        "# Frost\n\nFrost came early. The frost stayed.\n",
    );
    p.home.save("Same.md", "# Same\n\nOne night of frost.\n");
    p.work.save("Same.md", "# Same\n\nOne night of frost.\n");
    p.work.save("Reed.md", "# Reed\n\nReeds by the lake.\n");
    let answer = p.work.ok("search", json!({ "query": "frost" }));
    assert_eq!(
        paths(&answer["results"]),
        ["home:Frost.md", "Same.md", "home:Same.md"]
    );
    assert_eq!(answer["more"], false);
    assert!(answer.get("unreadable_records").is_none());
    let first = p.work.ok("search", json!({ "query": "frost", "limit": 2 }));
    assert_eq!(paths(&first["results"]), ["home:Frost.md", "Same.md"]);
    let rest = json!({ "query": "frost", "limit": 2, "cursor": first["cursor"] });
    assert_eq!(found(&p.work, rest), ["home:Same.md"]);
}

#[test]
fn a_verbatim_match_in_one_archive_outranks_shared_words_in_the_other() {
    let p = pair();
    p.home
        .save("Lamp.md", "# Lamp\n\nUse a dim red lamp after dusk.\n");
    p.work
        .save("Words.md", "# Words\n\nA lamp that is red and dim.\n");
    assert_eq!(
        found(&p.work, json!({ "query": "dim red lamp" })),
        ["home:Lamp.md"]
    );
}

#[test]
fn a_search_without_words_lists_every_document_and_applies_its_filters_to_all() {
    let p = pair();
    let diary = "---\ndate: 2026-12-12\nkind: diary\ntopics: [Star Club]\n---\n# Night\n\nClear.\n";
    p.home.save("Night.md", diary);
    p.home.save("Other.md", "# Other\n\nCloudy.\n");
    p.work.save("Zenith.md", "# Zenith\n\nOverhead.\n");
    assert_eq!(
        found(&p.work, json!({})),
        ["Zenith.md", "home:Night.md", "home:Other.md"]
    );
    for filters in [
        json!({ "topic": "star club" }),
        json!({ "kind": "diary", "date_from": "2026-12-01" }),
    ] {
        assert_eq!(
            found(&p.work, json!({ "filters": filters })),
            ["home:Night.md"]
        );
    }
}

#[test]
fn a_request_can_be_restricted_to_one_record() {
    let p = pair();
    p.home.save("Frost.md", "# Frost\n\nAt home.\n");
    p.work.save("Frost.md", "# Frost\n\nAt work.\n");
    let search = |record: &str| found(&p.work, json!({ "query": "frost", "record": record }));
    assert_eq!(search("home"), ["home:Frost.md"]);
    assert_eq!(search("work"), ["Frost.md"]);
    let by_option = |args: &[&str], request: &str| p.work.stream(args, request)[0].clone();
    let option = ["search", "--record", "home"];
    let answer = by_option(&option, r#"{"query": "frost"}"#);
    assert_eq!(paths(&answer["results"]), ["home:Frost.md"]);
    let answer = by_option(&option, r#"{"query": "frost", "record": "work"}"#);
    assert_eq!(paths(&answer["results"]), ["Frost.md"]);
    assert_eq!(paths(&by_option(&option, "")["results"]), ["home:Frost.md"]);
    for (op, request) in [
        ("search", json!({ "record": "studio" })),
        ("similar", json!({ "quote": "frost", "record": "studio" })),
        ("read", json!({ "path": "Frost.md", "record": "studio" })),
        ("related", json!({ "path": "Frost.md", "record": "studio" })),
        ("vocabulary", json!({ "record": "studio" })),
        ("status", json!({ "record": "studio" })),
        ("embed", json!({ "record": "studio" })),
    ] {
        assert_eq!(p.work.code(op, request), "unknown_record", "{op}");
    }
}

#[test]
fn a_cited_document_is_read_where_it_is() {
    let p = pair();
    let reference = p.home.save("Lamp.md", "# Lamp\n\nUse a dim red lamp.\n");
    let cited = format!("home/archive:{reference}");
    let expected = p.home.ok("read", json!({ "reference": reference }));
    for request in [
        json!({ "reference": cited }),
        json!({ "reference": reference, "record": "home" }),
        json!({ "reference": cited, "record": "home" }),
        json!({ "path": "Lamp.md", "record": "home" }),
    ] {
        let mut answer = p.work.ok("read", request);
        assert_eq!(
            answer.as_object_mut().unwrap().remove("record"),
            Some(json!("home"))
        );
        assert_eq!(answer, expected);
    }
    for request in [
        json!({ "reference": reference }),
        json!({ "path": "Lamp.md" }),
        json!({ "reference": cited, "record": "work" }),
    ] {
        assert_eq!(p.work.code("read", request), "unknown_reference");
    }
    let own = p.work.save("Own.md", "# Own\n");
    let answer = p.work.ok(
        "read",
        json!({ "reference": format!("work/archive:{own}") }),
    );
    assert_eq!(answer["reference"], json!(own));
    assert!(answer.get("record").is_none());
}

#[test]
fn a_reference_follows_what_became_of_the_document_in_the_other_archive() {
    let p = pair();
    let home = &p.home;
    let kept = home.save("Kept.md", "# Kept\n\nAll of it.\n");
    let merged = home.save("Merged.md", "# Merged\n");
    let gone = home.save("Gone.md", "# Gone\n");
    found(&p.work, json!({}));
    let version = |id: &str| home.ok("read", json!({ "reference": id }))["version"].clone();
    let sources = json!([{ "reference": merged, "version": version(&merged) }]);
    home.ok(
        "merge",
        json!({ "reference": kept, "version": version(&kept), "sources": sources }),
    );
    home.ok(
        "remove",
        json!({ "reference": gone, "version": version(&gone) }),
    );
    let read = |id: &str| json!({ "reference": format!("home/archive:{id}") });
    assert_eq!(p.work.ok("read", read(&merged))["reference"], json!(kept));
    assert_eq!(p.work.code("read", read(&gone)), "trashed");
    home.ok("purge", json!({ "references": [gone] }));
    assert_eq!(p.work.code("read", read(&gone)), "removed");
    assert_eq!(p.work.code("read", read("nothing")), "unknown_reference");
}

#[test]
fn similar_compares_a_document_with_both_archives() {
    let p = pair();
    let text = "# Lamp\n\nUse a dim red lamp to keep your eyes adjusted to the dark.\n";
    let reference = p.home.save("Lamp.md", text);
    p.home.save("Lamp copy.md", text);
    let own = p.work.save("Own lamp.md", text);
    p.work.save("Bread.md", "# Bread\n\nKnead it twice.\n");
    // Equally similar documents of one archive come in no particular order.
    let similar = |request: Value| {
        let mut found = paths(&p.work.ok("similar", request)["results"]);
        found.sort();
        found
    };
    assert_eq!(
        similar(json!({ "reference": own })),
        ["home:Lamp copy.md", "home:Lamp.md"]
    );
    let cited = format!("home/archive:{reference}");
    assert_eq!(
        similar(json!({ "reference": cited })),
        ["Own lamp.md", "home:Lamp copy.md"]
    );
    assert_eq!(
        similar(json!({ "reference": cited, "record": "work" })),
        ["Own lamp.md"]
    );
    assert_eq!(
        similar(json!({ "reference": reference, "record": "home" })),
        ["home:Lamp copy.md"]
    );
    let quote = json!({ "quote": "keep your eyes adjusted to the dark", "reference": cited });
    assert_eq!(similar(quote), ["Own lamp.md", "home:Lamp copy.md"]);
}

#[test]
fn relations_stay_within_the_archive_they_start_from() {
    let p = pair();
    let front = "---\ntopics: [Star Club]\n---\n";
    let guide = p.home.save(
        "Guide.md",
        &format!("{front}# Guide\n\nSee [[Night]] and [[Nowhere]].\n"),
    );
    p.home.save("Night.md", &format!("{front}# Night\n"));
    p.work.save("Night.md", &format!("{front}# Night\n"));
    let related = p.work.ok(
        "related",
        json!({ "reference": format!("home/archive:{guide}") }),
    );
    assert_eq!(related["record"], "home");
    assert_eq!(paths(&related["links"]), ["home:Night.md"]);
    assert_eq!(related["unresolved"], json!(["[[Nowhere]]"]));
    assert_eq!(paths(&related["shared"]), ["home:Night.md"]);
    let own = p.work.ok("related", json!({ "path": "Night.md" }));
    assert!(own.get("record").is_none());
    assert_eq!(own["shared"], json!([]));
    assert_eq!(own["backlinks"], json!([]));
}

#[test]
fn choices_made_in_the_other_archive_count_there_and_only_there() {
    let p = pair();
    let reference = p.home.save("Night.md", "# Night\n\nClear sky.\n");
    p.home.ok(
        "classify",
        json!({ "reference": reference, "set": { "topics": ["Star Club"], "tags": ["frost"] } }),
    );
    p.home.ok(
        "decide",
        json!({ "verdict": "confirm", "alias": { "topic": "Star Club", "alias": "Stargazers" } }),
    );
    p.work.save("Own.md", "# Own\n\nStar Club meets.\n");
    assert_eq!(
        found(&p.work, json!({ "filters": { "topic": "Stargazers" } })),
        ["home:Night.md"]
    );
    assert_eq!(
        p.work.ok("vocabulary", json!({ "prefix": "st" })),
        json!({
            "topics": [{ "name": "Star Club", "aliases": ["Stargazers"], "record": "home" }],
            "tags": [],
        })
    );
    assert_eq!(
        p.work.ok("vocabulary", json!({ "record": "home" }))["tags"],
        json!([{ "name": "frost", "record": "home" }])
    );
    // What was filed here does not take over a topic from there.
    let own = p.work.ok("read", json!({ "path": "Own.md" }));
    assert_eq!(own["classification"]["topics"], json!([]));
}

#[test]
fn status_tells_about_each_record() {
    let p = pair();
    p.home.save("One.md", "# One\n");
    let status = p.work.ok("status", json!({}));
    assert_eq!(status["documents"], 0);
    let home = &status["records"][0];
    assert_eq!(home["record"], "home");
    assert_eq!(home["documents"], 1);
    assert_eq!(home["archive_dir"], p.home.archive.to_str().unwrap());
    let index = Path::new(home["index_dir"].as_str().unwrap());
    assert!(index.starts_with(&p.work.data));
    let only = p.work.ok("status", json!({ "record": "home" }));
    for field in ["record", "documents", "archive_dir", "index_dir"] {
        assert_eq!(only[field], home[field]);
    }
    let own = p.work.ok("status", json!({ "record": "work" }));
    assert_eq!(own["documents"], 0);
    assert!(own.get("records").is_none());
}

#[cfg(unix)]
#[test]
fn an_archive_without_write_permission_is_read_and_left_as_it_was() {
    use std::os::unix::fs::PermissionsExt;
    let p = pair();
    let home = &p.home.archive;
    let reference = p
        .home
        .save("Lamp.md", "# Lamp\n\nA dim red lamp. [[Gone]]\n");
    // Nothing in this one tells its identity, and nothing there noted it yet.
    fs::write(home.join("Plain.md"), "# Plain\n\nA red door.\n").unwrap();
    p.home.ok("browse", json!({}));
    fs::write(home.join("Later.md"), "# Later\n\nA red boat.\n").unwrap();
    fs::rename(home.join("Plain.md"), home.join("Moved.md")).unwrap();
    let before = files(home);
    let mode = |bits: u32| {
        for (path, _) in files(home) {
            if path.is_dir() {
                fs::set_permissions(&path, fs::Permissions::from_mode(bits)).unwrap();
            }
        }
        fs::set_permissions(home, fs::Permissions::from_mode(bits)).unwrap();
    };
    mode(0o555);
    let cited = format!("home/archive:{reference}");
    let lookups = [
        ("search", json!({ "query": "red" })),
        ("similar", json!({ "reference": cited })),
        ("read", json!({ "reference": cited })),
        ("related", json!({ "reference": cited })),
        ("vocabulary", json!({})),
        ("status", json!({})),
        ("save", json!({ "key": "k", "text": "# Own\n" })),
        ("refresh", json!({})),
        ("browse", json!({})),
        ("propose", json!({})),
    ];
    let answers: Vec<Value> = lookups
        .iter()
        .map(|(op, request)| p.work.ask(op, request.clone()))
        .collect();
    let again = found(&p.work, json!({ "query": "red" }));
    mode(0o755);
    for ((op, _), answer) in lookups.iter().zip(&answers) {
        assert!(answer.get("error").is_none(), "{op}: {answer}");
        assert!(answer.get("unreadable_records").is_none(), "{op}: {answer}");
    }
    let all = ["home:Lamp.md", "home:Later.md", "home:Moved.md"];
    assert_eq!(paths(&answers[0]["results"]), all);
    assert_eq!(again, all);
    assert_eq!(files(home), before);
}

#[test]
fn a_file_changed_in_the_other_archive_is_found_by_its_new_text_and_not_repaired() {
    let p = pair();
    let reference = p.home.save("Lamp.md", "# Lamp\n\nA dim red lamp.\n");
    p.home.save("Link.md", "# Link\n\nSee [lamp](Lamp.md).\n");
    assert_eq!(found(&p.work, json!({ "query": "red" })).len(), 1);
    let home = &p.home.archive;
    let text = fs::read_to_string(home.join("Lamp.md")).unwrap();
    fs::create_dir(home.join("Light")).unwrap();
    fs::write(
        home.join("Light/Lantern.md"),
        text.replace("red lamp", "green lantern"),
    )
    .unwrap();
    fs::remove_file(home.join("Lamp.md")).unwrap();
    let before = files(home);
    assert_eq!(
        found(&p.work, json!({ "query": "green lantern" })),
        ["home:Light/Lantern.md"]
    );
    assert_eq!(found(&p.work, json!({ "query": "red" })), [""; 0]);
    let read = p.work.ok(
        "read",
        json!({ "reference": format!("home/archive:{reference}") }),
    );
    assert_eq!(read["relative_path"], "Light/Lantern.md");
    assert_eq!(files(home), before);
}

#[test]
fn a_change_that_names_another_record_is_refused() {
    let p = pair();
    let theirs = p.home.save("Lamp.md", "# Lamp\n\nA dim red lamp.\n");
    let own = p.work.save("Own.md", "# Own\n\nText.\n");
    let cited = format!("home/archive:{theirs}");
    let version = p.home.ok("read", json!({ "reference": theirs }))["version"].clone();
    let before = files(&p.home.archive);
    let mine = files(&p.work.archive);
    for (op, request) in [
        (
            "save",
            json!({ "key": "a", "text": "# A\n", "record": "home" }),
        ),
        (
            "save",
            json!({ "key": "a", "text": "# A\n", "related": [cited] }),
        ),
        (
            "revise",
            json!({ "reference": cited, "version": version, "text": "# X\n" }),
        ),
        (
            "revise",
            json!({ "path": "Lamp.md", "record": "home", "version": version, "text": "# X\n" }),
        ),
        (
            "classify",
            json!({ "reference": cited, "set": { "tags": ["x"] } }),
        ),
        ("suggest", json!({ "reference": own, "related": [cited] })),
        ("suggest", json!({ "reference": cited, "tags": ["x"] })),
        (
            "decide",
            json!({ "verdict": "reject", "pair": [own, cited] }),
        ),
        (
            "decide",
            json!({ "verdict": "confirm", "original": cited, "copy": "Copy.md" }),
        ),
        (
            "move",
            json!({ "reference": cited, "destination": "Else/", "version": version }),
        ),
        (
            "move",
            json!({ "reference": cited, "destination": "Else/" }),
        ),
        ("repair", json!({ "reference": cited, "version": version })),
        ("remove", json!({ "reference": cited, "version": version })),
        (
            "merge",
            json!({ "reference": own, "sources": [{ "reference": cited, "version": version }] }),
        ),
        (
            "merge",
            json!({ "reference": own, "sources": [{ "path": "Lamp.md", "record": "home" }] }),
        ),
        (
            "split",
            json!({ "key": "s", "reference": own, "version": "v", "text": "# Own\n",
                    "parts": [{ "text": "# P\n", "related": [cited] }] }),
        ),
        ("restore", json!({ "reference": cited })),
        ("purge", json!({ "references": [cited] })),
        ("trash", json!({ "record": "home" })),
        ("propose", json!({ "record": "home" })),
        ("refresh", json!({ "record": "home" })),
        ("browse", json!({ "record": "home" })),
        (
            "save",
            json!({ "key": "a", "text": "# A\n", "record": "studio" }),
        ),
    ] {
        assert_eq!(
            p.work.code(op, request.clone()),
            "foreign_record",
            "{op} {request}"
        );
    }
    assert_eq!(files(&p.home.archive), before);
    assert_eq!(files(&p.work.archive), mine);
    p.work.ok(
        "save",
        json!({ "key": "a", "text": "# A\n\nSee home/archive:x.\n", "record": "work" }),
    );
}

#[test]
fn nothing_of_the_other_archive_reaches_the_own_one() {
    let p = pair();
    p.home.save(
        "Frostbloom.md",
        "---\ntopics: [Frostbloom]\n---\n# Frostbloom\n\nFrostbloom on the pane.\n",
    );
    p.work.save("Own.md", "# Own\n\nNo flowers.\n");
    assert_eq!(
        found(&p.work, json!({ "query": "Frostbloom" })),
        ["home:Frostbloom.md"]
    );
    p.work.ok("refresh", json!({}));
    p.work.ok("browse", json!({}));
    p.work.ok("propose", json!({}));
    assert!(!holds(&p.work.archive, "Frostbloom"));
    assert!(!holds(&p.work.data.join("archive-index"), "Frostbloom"));
    assert!(!holds(&p.work.data.join("archive-state"), "Frostbloom"));
    assert!(holds(&p.work.data, "Frostbloom"));
    assert!(!holds(&p.home.archive, "No flowers"));
}

#[test]
fn a_document_removed_in_the_other_archive_leaves_no_trace_here() {
    let p = pair();
    let texts = "The code is hunter2 and the door is green.";
    let leak = p
        .home
        .save("Hunter2 code.md", &format!("# Hunter2 code\n\n{texts}\n"));
    p.home.save("Door.md", "# Door\n\nThe door has a code.\n");
    assert_eq!(found(&p.work, json!({})).len(), 2);
    assert!(holds(&p.work.data, "hunter2"));
    let version = p.home.ok("read", json!({ "reference": leak }))["version"].clone();
    p.home
        .ok("remove", json!({ "reference": leak, "version": version }));
    p.home.ok("purge", json!({ "references": [leak] }));
    assert_eq!(found(&p.work, json!({})), ["home:Door.md"]);
    for text in ["hunter2", "Hunter2", "door is green"] {
        assert!(!holds(&p.work.data, text), "{text}");
    }
}

#[test]
fn an_archive_that_cannot_be_read_is_named_and_the_rest_is_answered() {
    let p = pair();
    let reference = p.home.save("Frost.md", "# Frost\n\nAt home.\n");
    p.work.save("Frost.md", "# Frost\n\nAt work.\n");
    let search = json!({ "query": "frost" });
    assert_eq!(
        found(&p.work, search.clone()),
        ["Frost.md", "home:Frost.md"]
    );
    let away = p.dir.path().join("away");
    fs::rename(&p.home.archive, &away).unwrap();
    let check = || {
        let answer = p.work.ok("search", search.clone());
        assert_eq!(paths(&answer["results"]), ["Frost.md"]);
        assert_eq!(answer["unreadable_records"], json!(["home"]));
        for (op, request) in [
            ("similar", json!({ "path": "Frost.md" })),
            ("vocabulary", json!({})),
            ("status", json!({})),
        ] {
            let answer = p.work.ok(op, request);
            assert_eq!(answer["unreadable_records"], json!(["home"]), "{op}");
        }
        let own = p.work.ok("search", json!({ "record": "work" }));
        assert!(own.get("unreadable_records").is_none());
        for (op, request) in [
            ("search", json!({ "record": "home" })),
            ("status", json!({ "record": "home" })),
            (
                "read",
                json!({ "reference": format!("home/archive:{reference}") }),
            ),
        ] {
            assert_eq!(p.work.code(op, request), "unreadable_record", "{op}");
        }
    };
    check();
    assert!(!p.home.archive.exists());
    // A folder no archive was ever kept in is the wrong one.
    fs::create_dir(&p.home.archive).unwrap();
    check();
    assert_eq!(files(&p.home.archive).len(), 0);
    fs::remove_dir(&p.home.archive).unwrap();
    fs::rename(&away, &p.home.archive).unwrap();
    // Rules that cannot be read could change what every filter finds.
    let rules = p.home.archive.join(".akasha/rules.json");
    fs::write(&rules, "{").unwrap();
    check();
    fs::remove_file(&rules).unwrap();
    assert_eq!(found(&p.work, search), ["Frost.md", "home:Frost.md"]);
}

#[cfg(unix)]
#[test]
fn an_archive_read_in_part_answers_and_is_named_as_incomplete() {
    use std::os::unix::fs::PermissionsExt;
    let p = pair();
    p.home.save("Shut/Frost.md", "# Frost\n\nBehind a door.\n");
    p.home.save("Open.md", "# Open\n\nNo frost here.\n");
    let shut = p.home.archive.join("Shut");
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o000)).unwrap();
    let all = p.work.ok("search", json!({}));
    let home = p.work.ok("search", json!({ "record": "home" }));
    let reference = home["results"][0]["reference"].clone();
    let open = p
        .work
        .ok("read", json!({ "record": "home", "reference": reference }));
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(open["unreadable_records"], json!(["home"]));
    for answer in [all, home] {
        assert_eq!(paths(&answer["results"]), ["home:Open.md"]);
        assert_eq!(answer["unreadable_records"], json!(["home"]));
    }
}

#[test]
fn decisions_that_have_not_arrived_whole_are_named_as_missing() {
    let p = pair();
    let reference = p.home.save("Frost.md", "# Frost\n");
    p.home.ok(
        "classify",
        json!({ "reference": reference, "set": { "topics": [], "tags": ["cold"] } }),
    );
    let all = files(&p.home.archive);
    let mut journals = all
        .keys()
        .filter(|path| path.extension().is_some_and(|e| e == "jsonl"));
    let journal = journals.next().unwrap();
    let text = fs::read(journal).unwrap();
    fs::write(journal, &text[..text.len() - 1]).unwrap();
    let search = json!({ "tags": ["cold"] });
    let answer = p.work.ok("search", search.clone());
    assert_eq!(answer["unreadable_records"], json!(["home"]));
    fs::write(journal, &text).unwrap();
    let answer = p.work.ok("search", search);
    assert_eq!(paths(&answer["results"]), ["home:Frost.md"]);
    assert!(answer.get("unreadable_records").is_none());
}

#[test]
fn the_index_goes_when_the_record_or_its_folder_is_no_longer_named() {
    let p = pair();
    p.home.save("Frostbloom.md", "# Frostbloom\n");
    assert_eq!(found(&p.work, json!({})), ["home:Frostbloom.md"]);
    assert!(holds(&p.work.data, "Frostbloom"));
    let studio = Secretary::in_dir(p.dir.path(), "studio");
    studio.save("Reed.md", "# Reedbed\n");
    p.work.reads(one_record(&studio.archive));
    p.work.ok("save", json!({ "key": "k", "text": "# Own\n" }));
    assert!(!holds(&p.work.data, "Frostbloom"));
    assert_eq!(
        found(&p.work, json!({ "record": "home" })),
        ["home:Reed.md"]
    );
    assert!(holds(&p.work.data, "Reedbed"));
    fs::remove_file(p.work.data.join("records.json")).unwrap();
    assert_eq!(found(&p.work, json!({})), ["Inbox/Own.md"]);
    assert!(!holds(&p.work.data, "Reedbed"));
}

#[test]
fn an_archive_that_meets_the_indexes_of_others_is_refused_and_left_alone() {
    for place in ["archive-records", "archive-records/mine/deep", "."] {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("work");
        let archive = data.join(place);
        let indexed = data.join("archive-records").join("a".repeat(64));
        fs::create_dir_all(&indexed).unwrap();
        fs::create_dir_all(&archive).unwrap();
        fs::write(indexed.join("Frost.md"), "# Frost\n").unwrap();
        let work = Secretary { data, archive };
        assert_eq!(work.code("search", json!({})), "invalid_configuration");
        assert!(indexed.join("Frost.md").exists());
    }
}

#[test]
fn settings_without_another_archive_name_no_record_here() {
    let p = pair();
    p.work.save("Own.md", "# Own\n");
    let memories = p.dir.path().join("shared/memories");
    for settings in [
        json!({ "version": 1, "name": "work" }),
        json!({ "version": 1, "name": "work", "read": { "home": { "cortex": memories } } }),
    ] {
        p.work.reads(settings);
        let answer = p.work.ok("search", json!({}));
        assert_eq!(paths(&answer["results"]), ["Own.md"]);
        assert!(answer.get("unreadable_records").is_none());
        assert_eq!(
            p.work.code("search", json!({ "record": "home" })),
            "unknown_record"
        );
        assert_eq!(
            p.work
                .code("remove", json!({ "path": "Own.md", "record": "home" })),
            "foreign_record"
        );
    }
}

#[test]
fn settings_that_cannot_be_used_stop_every_command() {
    let p = pair();
    let folder = &p.home.archive;
    let own = &p.work.archive;
    let shared = p.dir.path().join("shared");
    let read = |read: Value| json!({ "version": 1, "name": "work", "read": read });
    let at = |folder: &Path| read(json!({ "home": { "archive": folder } }));
    for settings in [
        json!([]),
        json!({ "version": 2 }),
        json!({ "name": "work" }),
        json!({ "version": 1 }),
        read(json!({ "home": {} })),
        json!({ "version": 1, "write": {} }),
        json!({ "version": 1, "name": "wo/rk" }),
        json!({ "version": 1, "name": " " }),
        read(json!({ "home": { "archive": "shared" } })),
        read(json!({ "home": { "cortex": "shared" } })),
        read(json!({ "home": { "archive": folder, "tasks": "/x" } })),
        read(json!({ "ho/me": { "archive": folder } })),
        read(json!({ "ho:me": { "archive": folder } })),
        read(json!({ "": { "archive": folder } })),
        read(json!({ "work": { "archive": folder } })),
        at(own),
        at(&own.join(".")),
        at(&shared.join("absent/../work")),
        at(&own.join("Topics")),
        at(&shared),
        read(json!({ "home": { "cortex": shared } })),
        at(&p.work.data),
        at(&p.work.data.join("archive-records/x")),
    ] {
        p.work.reads(settings.clone());
        for (op, request) in [
            ("search", json!({})),
            ("save", json!({ "key": "k", "text": "# X\n" })),
            ("status", json!({})),
        ] {
            let answer = p.work.ask(op, request);
            assert_eq!(
                answer["error"]["code"], "invalid_configuration",
                "{settings}: {answer}"
            );
            assert!(!answer.to_string().contains("shared"), "{answer}");
        }
        // Refused before anything is written where another archive may be.
        assert!(!own.exists(), "{settings}");
    }
    fs::write(p.work.data.join("records.json"), "{").unwrap();
    assert_eq!(p.work.code("search", json!({})), "invalid_configuration");
}

#[cfg(unix)]
#[test]
fn a_link_to_the_own_archive_is_recognized_among_the_settings() {
    let p = pair();
    fs::remove_file(p.work.data.join("records.json")).unwrap();
    p.work.save("Own.md", "# Own\n");
    let link = p.dir.path().join("link");
    std::os::unix::fs::symlink(&p.work.archive, &link).unwrap();
    p.work.reads(one_record(&link));
    assert_eq!(p.work.code("search", json!({})), "invalid_configuration");
}

#[test]
fn commands_that_read_another_archive_for_the_first_time_do_not_disturb_each_other() {
    let p = pair();
    for i in 0..300 {
        let text = format!("# Note {i}\n\nFrost on pane {i}.\n");
        fs::write(p.home.archive.join(format!("Note {i}.md")), text).unwrap();
    }
    std::thread::scope(|scope| {
        let search = || {
            p.work
                .ok("search", json!({ "query": "frost", "limit": 300 }))
        };
        let commands: Vec<_> = (0..8).map(|_| scope.spawn(search)).collect();
        for command in commands {
            assert_eq!(paths(&command.join().unwrap()["results"]).len(), 300);
        }
    });
}
