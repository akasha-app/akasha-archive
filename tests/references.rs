//! An archive that is named as a reference is read and never changed.
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// One secretary: a directory of Akasha and an archive that lies elsewhere.
struct Secretary {
    akasha: PathBuf,
    archive: PathBuf,
}

impl Secretary {
    fn in_dir(dir: &Path, name: &str) -> Self {
        let secretary = Self {
            akasha: dir.join(name),
            archive: dir.join("shared").join(name),
        };
        fs::create_dir_all(&secretary.archive).unwrap();
        secretary.reads(&[]);
        secretary
    }

    fn component(&self) -> PathBuf {
        self.akasha.join("archive")
    }

    fn reads(&self, references: &[(&str, &Path)]) {
        let mut settings = format!("data = '{}'\n[references]\n", self.archive.display());
        for (name, folder) in references {
            settings += &format!("{name} = '{}'\n", folder.display());
        }
        fs::create_dir_all(self.component()).unwrap();
        fs::write(self.component().join("config.toml"), settings).unwrap();
    }

    fn ask(&self, op: &str, request: Value) -> Value {
        let mut child = Command::new(env!("CARGO_BIN_EXE_akasha-archive"))
            .arg(op)
            .env("AKASHA_DIR", &self.akasha)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        // A command that fails at once does not read its input.
        let mut stdin = child.stdin.take().unwrap();
        let _ = stdin.write_all(request.to_string().as_bytes());
        drop(stdin);
        serde_json::from_slice(&child.wait_with_output().unwrap().stdout).unwrap()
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
    work.reads(&[("home", &home.archive)]);
    Pair { dir, home, work }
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
    assert!(answer.get("unreadable").is_none());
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
fn a_reference_from_a_result_leads_to_the_document_where_it_is() {
    let p = pair();
    let theirs = p.home.save("Lamp.md", "# Lamp\n\nUse a dim red lamp.\n");
    let answer = p.work.ok("search", json!({ "query": "lamp" }));
    let reference = &answer["results"][0]["reference"];
    assert_eq!(*reference, format!("home/{theirs}"));
    let mut read = p.work.ok("read", json!({ "reference": reference }));
    let mut expected = p.home.ok("read", json!({ "reference": theirs }));
    expected["record"] = json!("home");
    expected["reference"] = reference.clone();
    assert_eq!(read, expected);
    read = p.work.ok("related", json!({ "reference": reference }));
    assert_eq!(read["reference"], *reference);
    for request in [
        json!({ "reference": theirs }),
        json!({ "path": "Lamp.md" }),
        json!({ "reference": format!("studio/{theirs}") }),
    ] {
        assert_eq!(p.work.code("read", request), "unknown_reference");
    }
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
    let read = |id: &str| json!({ "reference": format!("home/{id}") });
    assert_eq!(
        p.work.ok("read", read(&merged))["reference"],
        format!("home/{kept}")
    );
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
    let cited = format!("home/{reference}");
    assert_eq!(
        similar(json!({ "reference": cited })),
        ["Own lamp.md", "home:Lamp copy.md"]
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
    let related = p
        .work
        .ok("related", json!({ "reference": format!("home/{guide}") }));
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
        p.work.ok("vocabulary", json!({ "prefix": "fr" }))["tags"],
        json!([{ "name": "frost", "record": "home" }])
    );
    // What was filed here does not take over a topic from there.
    let own = p.work.ok("read", json!({ "path": "Own.md" }));
    assert_eq!(own["classification"]["topics"], json!([]));
}

#[test]
fn status_tells_about_each_reference() {
    let p = pair();
    p.home.save("One.md", "# One\n");
    let status = p.work.ok("status", json!({}));
    assert_eq!(status["documents"], 0);
    let home = &status["records"][0];
    assert_eq!(home["record"], "home");
    assert_eq!(home["documents"], 1);
    assert_eq!(home["archive_dir"], p.home.archive.to_str().unwrap());
    let index = Path::new(home["index_dir"].as_str().unwrap());
    assert!(index.starts_with(p.work.component().join("cache")));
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
    let cited = format!("home/{reference}");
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
        let unreadable = answer["unreadable"].as_array();
        assert!(unreadable.is_none_or(Vec::is_empty), "{op}: {answer}");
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
    let read = p
        .work
        .ok("read", json!({ "reference": format!("home/{reference}") }));
    assert_eq!(read["relative_path"], "Light/Lantern.md");
    assert_eq!(files(home), before);
}

#[test]
fn a_change_that_names_a_document_of_a_reference_is_refused() {
    let p = pair();
    let theirs = p.home.save("Lamp.md", "# Lamp\n\nA dim red lamp.\n");
    let own = p.work.save("Own.md", "# Own\n\nText.\n");
    let cited = format!("home/{theirs}");
    let version = p.home.ok("read", json!({ "reference": theirs }))["version"].clone();
    let before = files(&p.home.archive);
    let mine = files(&p.work.archive);
    for (op, request) in [
        (
            "save",
            json!({ "key": "a", "text": "# A\n", "related": [cited] }),
        ),
        (
            "revise",
            json!({ "reference": cited, "version": version, "text": "# X\n" }),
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
            json!({ "reference": cited, "sources": [{ "reference": own }] }),
        ),
        (
            "split",
            json!({ "key": "s", "reference": own, "version": "v", "text": "# Own\n",
                    "parts": [{ "text": "# P\n", "related": [cited] }] }),
        ),
        ("restore", json!({ "reference": cited })),
        ("purge", json!({ "references": [cited] })),
    ] {
        let error = &p.work.ask(op, request.clone())["error"];
        assert_eq!(error["code"], "foreign_record", "{op} {request}");
        assert_eq!(
            error["message"],
            "the document belongs to a reference, which is only read; \
             save a document of your own instead"
        );
    }
    assert_eq!(files(&p.home.archive), before);
    assert_eq!(files(&p.work.archive), mine);
    p.work.ok(
        "save",
        json!({ "key": "a", "text": format!("# A\n\nSee {cited}.\n") }),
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
    assert!(!holds(
        &p.work.component().join("cache/index"),
        "Frostbloom"
    ));
    assert!(!holds(&p.work.component().join("local"), "Frostbloom"));
    assert!(holds(&p.work.component(), "Frostbloom"));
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
    assert!(holds(&p.work.component(), "hunter2"));
    let version = p.home.ok("read", json!({ "reference": leak }))["version"].clone();
    p.home
        .ok("remove", json!({ "reference": leak, "version": version }));
    p.home.ok("purge", json!({ "references": [leak] }));
    assert_eq!(found(&p.work, json!({})), ["home:Door.md"]);
    for text in ["hunter2", "Hunter2", "door is green"] {
        assert!(!holds(&p.work.component(), text), "{text}");
    }
}

#[test]
fn a_reference_that_is_away_is_passed_over_until_it_is_back() {
    let p = pair();
    let reference = p.home.save("Frost.md", "# Frost\n\nAt home.\n");
    p.work.save("Frost.md", "# Frost\n\nAt work.\n");
    let away = p.dir.path().join("away");
    fs::rename(&p.home.archive, &away).unwrap();
    for (op, request) in [
        ("search", json!({ "query": "frost" })),
        ("similar", json!({ "path": "Frost.md" })),
        ("vocabulary", json!({})),
        ("status", json!({})),
    ] {
        let answer = p.work.ok(op, request);
        assert!(answer.get("unreadable").is_none(), "{op}: {answer}");
        assert!(!answer.to_string().contains("\"home"), "{op}: {answer}");
    }
    let cited = json!({ "reference": format!("home/{reference}") });
    assert_eq!(p.work.code("read", cited.clone()), "unreadable");
    assert_eq!(p.work.code("remove", cited), "foreign_record");
    assert!(!p.home.archive.exists());
    fs::rename(&away, &p.home.archive).unwrap();
    assert_eq!(
        found(&p.work, json!({ "query": "frost" })),
        ["Frost.md", "home:Frost.md"]
    );
}

#[test]
fn a_folder_without_an_archive_is_an_empty_reference() {
    let p = pair();
    p.work.save("Own.md", "# Own\n");
    let empty = p.dir.path().join("empty");
    fs::create_dir(&empty).unwrap();
    p.work.reads(&[("home", &empty)]);
    let answer = p.work.ok("search", json!({}));
    assert_eq!(paths(&answer["results"]), ["Own.md"]);
    assert!(answer.get("unreadable").is_none());
    assert_eq!(files(&empty).len(), 0);
}

#[test]
fn a_reference_that_is_there_and_cannot_be_read_is_named() {
    let p = pair();
    let reference = p.home.save("Frost.md", "# Frost\n\nAt home.\n");
    p.work.save("Frost.md", "# Frost\n\nAt work.\n");
    let check = || {
        let answer = p.work.ok("search", json!({ "query": "frost" }));
        assert_eq!(paths(&answer["results"]), ["Frost.md"]);
        assert_eq!(answer["unreadable"], json!(["home"]));
        for (op, request) in [
            ("similar", json!({ "path": "Frost.md" })),
            ("vocabulary", json!({})),
            ("status", json!({})),
        ] {
            let answer = p.work.ok(op, request);
            assert_eq!(answer["unreadable"], json!(["home"]), "{op}");
        }
        let cited = json!({ "reference": format!("home/{reference}") });
        assert_eq!(p.work.code("read", cited), "unreadable");
        let own = p.work.ok("read", json!({ "path": "Frost.md" }));
        assert!(own.get("unreadable").is_none());
    };
    // Rules that cannot be read could change what every filter finds.
    let rules = p.home.archive.join(".akasha/rules.json");
    fs::write(&rules, "{").unwrap();
    check();
    fs::remove_file(&rules).unwrap();
    let file = p.dir.path().join("file");
    fs::write(&file, "").unwrap();
    p.work.reads(&[("home", &file)]);
    check();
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
    let reference = all["results"][0]["reference"].clone();
    let open = p.work.ok("read", json!({ "reference": reference }));
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(open["unreadable"], json!(["home"]));
    assert_eq!(paths(&all["results"]), ["home:Open.md"]);
    assert_eq!(all["unreadable"], json!(["home"]));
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
    assert_eq!(answer["unreadable"], json!(["home"]));
    fs::write(journal, &text).unwrap();
    let answer = p.work.ok("search", search);
    assert_eq!(paths(&answer["results"]), ["home:Frost.md"]);
    assert!(answer.get("unreadable").is_none());
}

#[test]
fn the_index_goes_when_the_reference_is_gone_or_names_another_folder() {
    let p = pair();
    p.home.save("Frostbloom.md", "# Frostbloom\n");
    assert_eq!(found(&p.work, json!({})), ["home:Frostbloom.md"]);
    assert!(holds(&p.work.component(), "Frostbloom"));
    let studio = Secretary::in_dir(p.dir.path(), "studio");
    studio.save("Reed.md", "# Reedbed\n");
    p.work.reads(&[("home", &studio.archive)]);
    p.work.ok("save", json!({ "key": "k", "text": "# Own\n" }));
    assert!(!holds(&p.work.component(), "Frostbloom"));
    assert_eq!(found(&p.work, json!({})), ["Inbox/Own.md", "home:Reed.md"]);
    assert!(holds(&p.work.component(), "Reedbed"));
    p.work.reads(&[]);
    assert_eq!(found(&p.work, json!({})), ["Inbox/Own.md"]);
    assert!(!holds(&p.work.component(), "Reedbed"));
}

#[test]
fn settings_that_cannot_be_used_stop_every_command_before_it_writes() {
    let p = pair();
    p.work.reads(&[("home", &p.work.archive)]);
    let before = files(&p.work.akasha);
    for (op, request) in [
        ("search", json!({})),
        ("save", json!({ "key": "k", "text": "# X\n" })),
        ("status", json!({})),
    ] {
        let answer = p.work.ask(op, request);
        assert_eq!(answer["error"]["code"], "invalid_configuration", "{op}");
        assert!(!answer.to_string().contains("shared"), "{answer}");
    }
    assert_eq!(files(&p.work.akasha), before);
    assert_eq!(files(&p.work.archive).len(), 0);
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

#[test]
fn erasing_names_what_another_archive_holds_and_what_could_not_be_read() {
    let p = pair();
    let reference = p
        .home
        .save("Router.md", "# Router\n\nIt is plum-otter-4417.\n");
    let found = p.work.ok("erase", json!({ "find": "plum-otter-4417" }));
    assert_eq!(found["items"], json!([]));
    assert_eq!(
        found["still_in"],
        json!([{ "in": "reference", "reference": format!("home/{reference}") }])
    );
    assert!(found.get("unreadable").is_none());
    let rules = p.home.archive.join(".akasha/rules.json");
    fs::write(&rules, "{").unwrap();
    let found = p.work.ok("erase", json!({ "find": "plum-otter-4417" }));
    assert_eq!(found["unreadable"], json!(["home"]));
}
