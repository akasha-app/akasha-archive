use super::fixture::*;
use akasha_archive::{Archive, Paths};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// One computer: data of its own and its copy of the archive directory.
struct Computer {
    paths: Paths,
    root: PathBuf,
}

impl Computer {
    fn new(dir: &Path, name: &str) -> Self {
        let root = dir.join(name).join("Writing");
        let akasha = dir.join(name).join("akasha");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(akasha.join("archive")).unwrap();
        let settings = format!("data = '{}'\n", root.display());
        std::fs::write(akasha.join("archive/config.toml"), settings).unwrap();
        Self {
            paths: Paths::new(akasha, dir),
            root,
        }
    }

    fn ok(&self, op: &str, request: Value) -> Value {
        let response = Archive::open(self.paths.clone())
            .unwrap()
            .handle(op, request.clone());
        assert!(
            response.get("error").is_none(),
            "{op} {request} failed: {response}"
        );
        response
    }

    /// What a synchronizing service does: the newer version of a file wins,
    /// and choices made on both sides leave a second version beside the first.
    fn send_to(&self, other: &Computer) {
        for file in files_below(&self.root) {
            let to = other.root.join(file.strip_prefix(&self.root).unwrap());
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            if to.exists() && file.extension() == Some("jsonl".as_ref()) {
                let (here, there) = (read(&file), read(&to));
                if !here.starts_with(&there) && !there.starts_with(&here) {
                    set_aside(&to, &here);
                    continue;
                }
            }
            let newer = !to.exists()
                || std::fs::metadata(&to).unwrap().len() < std::fs::metadata(&file).unwrap().len();
            if newer {
                std::fs::copy(&file, &to).unwrap();
            }
        }
    }

    fn tags(&self, reference: &Value) -> Vec<String> {
        let read = self.ok("read", json!({ "reference": reference }));
        read["classification"]["tags"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["value"].as_str().unwrap().to_string())
            .collect()
    }
}

fn read(file: &Path) -> String {
    std::fs::read_to_string(file).unwrap()
}

/// Puts another version of a file beside it, unless it is there already.
fn set_aside(file: &Path, text: &str) {
    let stem = file.file_stem().unwrap().to_str().unwrap();
    let free = (2..)
        .map(|n| file.with_file_name(format!("{stem} {n}.jsonl")))
        .find(|path| !path.exists() || read(path) == text)
        .unwrap();
    std::fs::write(free, text).unwrap();
}

/// The files with choices and how many choices each holds.
fn choices(root: &Path) -> BTreeMap<String, usize> {
    files_below(&root.join(".akasha/decisions"))
        .into_iter()
        .map(|file| {
            let name = file.file_name().unwrap().to_str().unwrap().to_string();
            (name, read(&file).lines().count())
        })
        .collect()
}

fn files_below(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            if entry.file_type().unwrap().is_dir() {
                pending.push(entry.path());
            } else {
                found.push(entry.path());
            }
        }
    }
    found
}

fn tag(reference: &Value, verdict: &str, value: &str) -> Value {
    json!({ "reference": reference, "facet": "tags", "value": value, "verdict": verdict })
}

#[test]
fn the_archive_directory_holds_no_database() {
    let dir = tempfile::tempdir().unwrap();
    let home = Computer::new(dir.path(), "home");
    let saved = home.ok("save", json!({ "key": "k", "text": "# Note\n\nBody.\n" }));
    home.ok("decide", tag(&saved["reference"], "confirm", "frost"));
    for file in files_below(&home.root) {
        let bytes = std::fs::read(&file).unwrap();
        assert!(
            !bytes.starts_with(b"SQLite format 3"),
            "{} is a database",
            file.display()
        );
    }
}

#[test]
fn a_second_computer_sees_the_documents_and_the_choices() {
    let dir = tempfile::tempdir().unwrap();
    let (home, work) = (
        Computer::new(dir.path(), "home"),
        Computer::new(dir.path(), "work"),
    );
    let saved = home.ok("save", json!({ "key": "k", "text": "# Note\n\nBody.\n" }));
    home.ok("decide", tag(&saved["reference"], "confirm", "frost"));
    home.ok(
        "decide",
        json!({ "alias": { "topic": "Star Club", "alias": "SC" }, "verdict": "confirm" }),
    );
    home.send_to(&work);
    assert_eq!(work.tags(&saved["reference"]), vec!["frost"]);
    let vocabulary = work.ok("vocabulary", json!({ "prefix": "SC" }));
    assert_eq!(vocabulary["topics"][0]["name"], "Star Club");
}

#[test]
fn choices_made_apart_are_all_kept_and_the_later_one_wins_a_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let (home, work) = (
        Computer::new(dir.path(), "home"),
        Computer::new(dir.path(), "work"),
    );
    let saved = home.ok("save", json!({ "key": "k", "text": "# Note\n\nBody.\n" }));
    let reference = &saved["reference"];
    home.send_to(&work);
    home.ok("decide", tag(reference, "confirm", "home-only"));
    home.ok("decide", tag(reference, "confirm", "disputed"));
    std::thread::sleep(std::time::Duration::from_millis(5));
    work.ok("decide", tag(reference, "confirm", "work-only"));
    work.ok("decide", tag(reference, "reject", "disputed"));
    home.send_to(&work);
    work.send_to(&home);
    for computer in [&home, &work] {
        let mut tags = computer.tags(reference);
        tags.sort();
        assert_eq!(tags, vec!["home-only", "work-only"]);
    }
}

#[test]
fn a_document_still_on_its_way_is_not_taken_for_a_removed_one() {
    let dir = tempfile::tempdir().unwrap();
    let (home, work) = (
        Computer::new(dir.path(), "home"),
        Computer::new(dir.path(), "work"),
    );
    std::fs::write(home.root.join("Plain.md"), "# Plain\n\nBody.\n").unwrap();
    let plain = home.ok("read", json!({ "path": "Plain.md" }));
    home.ok("decide", tag(&plain["reference"], "confirm", "frost"));
    home.send_to(&work);
    std::fs::remove_file(work.root.join("Plain.md")).unwrap();
    work.ok("refresh", json!({}));
    work.send_to(&home);
    home.send_to(&work);
    for computer in [&home, &work] {
        computer.ok("refresh", json!({}));
        assert_eq!(computer.tags(&plain["reference"]), vec!["frost"]);
    }
}

#[test]
fn a_moved_document_keeps_its_reference_in_whatever_order_the_move_arrives() {
    let orders = [
        ["choices", "new file", "removal"],
        ["choices", "removal", "new file"],
        ["new file", "choices", "removal"],
        ["new file", "removal", "choices"],
        ["removal", "choices", "new file"],
        ["removal", "new file", "choices"],
    ];
    for order in orders {
        let dir = tempfile::tempdir().unwrap();
        let (home, work) = (
            Computer::new(dir.path(), "home"),
            Computer::new(dir.path(), "work"),
        );
        std::fs::write(home.root.join("Old.md"), "# Plain\n\nBody.\n").unwrap();
        let plain = home.ok("read", json!({ "path": "Old.md" }));
        let reference = &plain["reference"];
        home.ok("decide", tag(reference, "confirm", "frost"));
        home.send_to(&work);
        assert_eq!(work.tags(reference), vec!["frost"]);
        home.ok(
            "move",
            json!({ "reference": reference, "destination": "New.md", "version": plain["version"] }),
        );

        for arrival in order {
            match arrival {
                "choices" => {
                    home.send_to(&work);
                    if order.iter().position(|a| *a == "new file")
                        > order.iter().position(|a| *a == "choices")
                    {
                        std::fs::remove_file(work.root.join("New.md")).unwrap();
                    }
                }
                "new file" => {
                    std::fs::copy(home.root.join("New.md"), work.root.join("New.md")).unwrap();
                }
                _ => std::fs::remove_file(work.root.join("Old.md")).unwrap(),
            }
            work.ok("refresh", json!({}));
        }

        work.send_to(&home);
        for computer in [&home, &work] {
            computer.ok("refresh", json!({}));
            let read = computer.ok("read", json!({ "path": "New.md" }));
            assert_eq!(&read["reference"], reference, "{order:?}");
            assert_eq!(computer.tags(reference), vec!["frost"], "{order:?}");
        }
    }
}

#[test]
fn a_moved_document_that_is_deleted_later_is_removed_everywhere() {
    let dir = tempfile::tempdir().unwrap();
    let (home, work) = (
        Computer::new(dir.path(), "home"),
        Computer::new(dir.path(), "work"),
    );
    std::fs::write(home.root.join("Old.md"), "# Plain\n\nBody.\n").unwrap();
    let plain = home.ok("read", json!({ "path": "Old.md" }));
    home.ok(
        "move",
        json!({ "reference": plain["reference"], "destination": "New.md", "version": plain["version"] }),
    );
    home.send_to(&work);
    work.ok("refresh", json!({}));
    for computer in [&home, &work] {
        std::fs::remove_file(computer.root.join("New.md")).unwrap();
        computer.ok("refresh", json!({}));
    }
    std::fs::write(home.root.join("New.md"), "# Another\n").unwrap();
    let another = home.ok("read", json!({ "path": "New.md" }));
    assert_ne!(another["reference"], plain["reference"]);
    home.send_to(&work);
    let there = work.ok("read", json!({ "path": "New.md" }));
    assert_eq!(there["reference"], another["reference"]);
}

#[test]
fn a_copy_set_aside_by_the_synchronizing_service_is_reported_not_preferred() {
    let dir = tempfile::tempdir().unwrap();
    let (home, work) = (
        Computer::new(dir.path(), "home"),
        Computer::new(dir.path(), "work"),
    );
    let saved = home.ok("save", json!({ "key": "k", "text": "# Note\n\nBody.\n" }));
    std::fs::copy(
        saved["path"].as_str().unwrap(),
        home.root.join("Inbox/Note 2.md"),
    )
    .unwrap();
    home.send_to(&work);
    let read = work.ok("read", json!({ "reference": saved["reference"] }));
    assert_eq!(read["relative_path"], "Inbox/Note.md");
    let refreshed = work.ok("refresh", json!({}));
    assert_eq!(
        refreshed["ambiguous"][0]["relative_path"],
        "Inbox/Note 2.md"
    );
}

#[test]
fn an_append_that_was_cut_short_does_not_hide_later_choices() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let home = Computer::new(dir.path(), "home");
    let saved = home.ok("save", json!({ "key": "k", "text": "# Note\n\nBody.\n" }));
    home.ok("decide", tag(&saved["reference"], "confirm", "lamp"));
    let journal = files_below(&home.root.join(".akasha"))
        .into_iter()
        .find(|p| p.extension() == Some("jsonl".as_ref()))
        .unwrap();
    std::fs::OpenOptions::new()
        .append(true)
        .open(journal)
        .unwrap()
        .write_all(b"{\"at\":17")
        .unwrap();
    home.ok("decide", tag(&saved["reference"], "confirm", "frost"));
    let work = Computer::new(dir.path(), "work");
    home.send_to(&work);
    assert_eq!(work.tags(&saved["reference"]), vec!["lamp", "frost"]);
}

#[test]
fn an_archive_made_anew_in_the_same_place_does_not_repeat_old_answers() {
    let mut f = Fixture::new();
    f.save("k", "# Note\n\nBody.\n", json!({}));
    let Fixture { dir, archive } = f;
    drop(archive);
    std::fs::remove_dir_all(dir.path().join("akasha/archive/data")).unwrap();
    let archive = Archive::open(Fixture::paths_in(dir.path())).unwrap();
    let mut f = Fixture { dir, archive };
    let saved = f.save("k", "# Note\n\nBody.\n", json!({}));
    assert_eq!(saved["repeat"], false);
    assert!(Path::new(saved["path"].as_str().unwrap()).exists());
}

#[test]
fn a_folder_that_moved_keeps_what_this_computer_was_told() {
    let mut f = Fixture::new();
    f.save("k", "# Note\n\nBody.\n", json!({}));
    let Fixture { dir, archive } = f;
    drop(archive);
    let moved = dir.path().join("Writing");
    let component = dir.path().join("akasha/archive");
    std::fs::rename(component.join("data"), &moved).unwrap();
    let settings = format!("data = '{}'\n", moved.display());
    std::fs::write(component.join("config.toml"), settings).unwrap();
    let archive = Archive::open(Fixture::paths_in(dir.path())).unwrap();
    let mut f = Fixture { dir, archive };
    let saved = f.save("k", "# Note\n\nBody.\n", json!({}));
    assert_eq!(saved["repeat"], true);
    assert_eq!(saved["path"], moved.join("Inbox/Note.md").to_str().unwrap());
}

#[test]
fn every_computer_notes_its_choices_about_a_document_in_the_same_file() {
    let dir = tempfile::tempdir().unwrap();
    let (home, work) = (
        Computer::new(dir.path(), "home"),
        Computer::new(dir.path(), "work"),
    );
    let save = |key: &str| {
        let saved = home.ok("save", json!({ "key": key, "text": format!("# {key}\n") }));
        saved["reference"].as_str().unwrap().to_string()
    };
    let mut ids = [save("a"), save("b")];
    ids.sort();
    let [first, second] = ids;
    home.ok("decide", tag(&json!(first), "confirm", "frost"));
    home.send_to(&work);
    work.ok("decide", tag(&json!(first), "confirm", "lamp"));
    work.ok(
        "decide",
        json!({ "pair": [second, first], "verdict": "confirm" }),
    );
    work.ok("decide", tag(&json!(second), "confirm", "frost"));
    work.ok(
        "decide",
        json!({ "alias": { "topic": "Star Club", "alias": "SC" }, "verdict": "confirm" }),
    );
    let files = choices(&work.root);
    let names: Vec<_> = files.keys().cloned().collect();
    let mut expected = [first, second, "aliases".into()].map(|name| format!("{name}.jsonl"));
    expected.sort();
    assert_eq!(names, expected);
    assert_eq!(files["aliases.jsonl"], 1);
}

#[test]
fn choices_are_read_whatever_their_file_is_called() {
    let dir = tempfile::tempdir().unwrap();
    let [home, work, studio] = ["home", "work", "studio"].map(|n| Computer::new(dir.path(), n));
    let saved = home.ok("save", json!({ "key": "k", "text": "# Note\n\nBody.\n" }));
    let id = saved["reference"].as_str().unwrap();
    home.send_to(&work);
    home.send_to(&studio);
    home.ok("decide", tag(&saved["reference"], "confirm", "home"));
    work.ok("decide", tag(&saved["reference"], "confirm", "work"));
    let decisions = |computer: &Computer| computer.root.join(".akasha/decisions");
    std::fs::create_dir_all(decisions(&studio)).unwrap();
    for (from, name) in [
        (&home, format!("{id} 2.jsonl")),
        (&work, "0123456789abcdef0123456789abcdef.jsonl".into()),
    ] {
        let file = decisions(from).join(format!("{id}.jsonl"));
        std::fs::copy(file, decisions(&studio).join(name)).unwrap();
    }
    let mut tags = studio.tags(&saved["reference"]);
    tags.sort();
    assert_eq!(tags, ["home", "work"]);
}

#[test]
fn an_identity_written_by_hand_does_not_lead_its_choices_out_of_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let home = Computer::new(dir.path(), "home");
    let text = "---\nakasha-id: ../../../escaped\n---\n# Note\n";
    std::fs::write(home.root.join("Note.md"), text).unwrap();
    home.ok(
        "decide",
        tag(&json!("../../../escaped"), "confirm", "frost"),
    );
    assert_eq!(home.tags(&json!("../../../escaped")), ["frost"]);
    assert_eq!(choices(&home.root).len(), 1);
}

#[test]
fn commands_that_open_a_new_archive_together_share_what_they_are_told() {
    let dir = tempfile::tempdir().unwrap();
    let home = Computer::new(dir.path(), "home");
    let saved: Vec<Value> = std::thread::scope(|scope| {
        let save = |i: usize| {
            let request = json!({ "key": format!("{i}"), "text": format!("# Note {i}\n") });
            home.ok("save", request)
        };
        let commands: Vec<_> = (0..8).map(|i| scope.spawn(move || save(i))).collect();
        commands.into_iter().map(|c| c.join().unwrap()).collect()
    });
    for (i, first) in saved.iter().enumerate() {
        let request = json!({ "key": format!("{i}"), "text": format!("# Note {i}\n") });
        let again = home.ok("save", request);
        assert_eq!(again["repeat"], true);
        assert_eq!(again["reference"], first["reference"]);
    }
}

#[test]
fn a_removal_and_a_return_reach_the_other_computer() {
    let dir = tempfile::tempdir().unwrap();
    let (home, work) = (
        Computer::new(dir.path(), "home"),
        Computer::new(dir.path(), "work"),
    );
    std::fs::write(home.root.join("Plain.md"), "# Plain\n\nBody.\n").unwrap();
    home.ok("refresh", json!({}));
    let plain = home.ok("read", json!({ "path": "Plain.md" }));
    let reference = json!({ "reference": plain["reference"] });
    home.send_to(&work);
    work.ok("refresh", json!({}));

    home.ok(
        "remove",
        json!({ "reference": plain["reference"], "version": plain["version"] }),
    );
    home.send_to(&work);
    // The decision can arrive before the file leaves its old place.
    work.ok("refresh", json!({}));
    std::fs::remove_file(work.root.join("Plain.md")).unwrap();
    work.ok("refresh", json!({}));
    let trash = work.ok("trash", json!({}));
    assert_eq!(trash["documents"][0]["reference"], plain["reference"]);
    assert_eq!(trash["documents"][0]["relative_path"], "Plain.md");

    work.ok("restore", reference.clone());
    std::fs::remove_dir_all(home.root.join(".akasha/trash")).unwrap();
    work.send_to(&home);
    home.ok("refresh", json!({}));
    let read = home.ok("read", json!({ "path": "Plain.md" }));
    assert_eq!(read["reference"], plain["reference"]);
    assert_eq!(home.ok("trash", json!({}))["documents"], json!([]));
}

#[test]
fn a_merged_reference_leads_to_the_merged_document_on_every_computer() {
    let dir = tempfile::tempdir().unwrap();
    let (home, work) = (
        Computer::new(dir.path(), "home"),
        Computer::new(dir.path(), "work"),
    );
    let a = home.ok("save", json!({ "key": "a", "text": "# A\n\nBody.\n" }));
    let b = home.ok("save", json!({ "key": "b", "text": "# B\n\nBody.\n" }));
    home.ok(
        "merge",
        json!({
            "reference": a["reference"],
            "version": a["version"],
            "sources": [{ "reference": b["reference"], "version": b["version"] }],
        }),
    );
    home.send_to(&work);
    let read = work.ok("read", json!({ "reference": b["reference"] }));
    assert_eq!(read["reference"], a["reference"]);
}

#[test]
fn a_purge_erases_kept_texts_of_a_document_removed_on_another_computer() {
    let dir = tempfile::tempdir().unwrap();
    let (home, work) = (
        Computer::new(dir.path(), "home"),
        Computer::new(dir.path(), "work"),
    );
    let saved = home.ok("save", json!({ "key": "k", "text": "# Note\n\nBody.\n" }));
    let stale = home.ok(
        "revise",
        json!({ "reference": saved["reference"], "version": "other", "text": "# Note\n\nKept.\n" }),
    );
    home.send_to(&work);
    work.ok(
        "remove",
        json!({ "reference": saved["reference"], "version": saved["version"] }),
    );
    work.send_to(&home);
    // The trash can arrive before the file leaves its old place.
    home.ok("purge", json!({ "references": [saved["reference"]] }));
    let read = Archive::open(home.paths.clone())
        .unwrap()
        .handle("read", json!({ "reference": stale["proposal"] }));
    assert_eq!(read["error"]["code"], "unknown_reference");
}
