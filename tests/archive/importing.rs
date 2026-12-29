use super::fixture::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const NIGHT: &str = "# Night\n\nThe comet showed after ten, see [the guide](guides/Lamp.md).\n";
const LAMP: &str = "---\nkind: guide\n---\n\n# Lamp\n\nA dim red lamp keeps the eyes adjusted.\n";

fn notes(f: &Fixture) -> PathBuf {
    let folder = f.dir.path().join("Old notes");
    write(&folder, "Night.md", NIGHT);
    write(&folder, "guides/Lamp.md", LAMP);
    folder
}

fn write(folder: &Path, name: &str, text: impl AsRef<[u8]>) {
    let path = folder.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn imported(f: &mut Fixture, folder: &Path) -> Value {
    f.ok("import", json!({ "folder": folder, "confirmed": true }))
}

fn column(entries: &Value, field: &str) -> Vec<String> {
    let entries = entries.as_array().unwrap().iter();
    entries
        .map(|e| e[field].as_str().unwrap().to_string())
        .collect()
}

fn count(f: &mut Fixture) -> u64 {
    f.ok("status", json!({}))["documents"].as_u64().unwrap()
}

#[test]
fn an_import_that_is_not_confirmed_shows_what_it_would_file_and_changes_nothing() {
    let mut f = Fixture::new();
    let folder = notes(&f);
    let preview = f.ok("import", json!({ "folder": folder }));
    assert_eq!(preview["imported"], false);
    assert_eq!(
        column(&preview["documents"], "relative_path"),
        ["Old notes/Night.md", "Old notes/guides/Lamp.md"]
    );
    assert_eq!(count(&mut f), 0);
    assert!(!f.root().join("Old notes").exists());
}

#[test]
fn an_import_files_the_writing_in_the_folders_it_had_and_finds_it() {
    let mut f = Fixture::new();
    let folder = notes(&f);
    let done = imported(&mut f, &folder);
    assert_eq!(done["imported"], true);
    assert_eq!(
        column(&done["documents"], "source"),
        ["Night.md", "guides/Lamp.md"]
    );
    let found = f.ok(
        "search",
        json!({ "query": "dim red lamp", "filters": { "kind": "guide" } }),
    );
    assert_eq!(
        references(&found),
        [column(&done["documents"], "reference")[1].clone()]
    );
}

#[test]
fn links_between_imported_documents_still_lead_to_each_other() {
    let mut f = Fixture::new();
    let folder = notes(&f);
    write(
        &folder,
        "Plan.md",
        "# Plan\n\nSee [a sketch](sketch.png).\n",
    );
    let done = imported(&mut f, &folder);
    let night = done["documents"][0].clone();
    assert_eq!(night["unresolved_links"], json!([]));
    assert_eq!(
        done["documents"][1]["unresolved_links"],
        json!(["sketch.png"])
    );
    let related = f.ok("related", json!({ "reference": night["reference"] }));
    assert_eq!(related["links"].as_array().unwrap().len(), 1);
}

#[test]
fn an_import_leaves_the_folder_as_it_was() {
    let mut f = Fixture::new();
    let folder = notes(&f);
    imported(&mut f, &folder);
    assert_eq!(
        std::fs::read_to_string(folder.join("Night.md")).unwrap(),
        NIGHT
    );
    assert_eq!(
        std::fs::read_to_string(folder.join("guides/Lamp.md")).unwrap(),
        LAMP
    );
}

#[test]
fn repeating_an_import_files_only_what_is_new() {
    let mut f = Fixture::new();
    let folder = notes(&f);
    let first = imported(&mut f, &folder);
    write(&folder, "Frost.md", "# Frost\n\nIce on the dome.\n");
    let again = imported(&mut f, &folder);
    assert_eq!(column(&again["documents"], "source"), ["Frost.md"]);
    assert_eq!(column(&again["skipped"], "reason"), ["kept", "kept"]);
    assert_eq!(
        column(&again["skipped"], "reference"),
        column(&first["documents"], "reference")
    );
    assert_eq!(count(&mut f), 3);
}

#[test]
fn two_files_of_the_folder_with_the_same_text_are_filed_once() {
    let mut f = Fixture::new();
    let folder = notes(&f);
    write(&folder, "Night copy.md", NIGHT);
    let done = imported(&mut f, &folder);
    assert_eq!(done["documents"].as_array().unwrap().len(), 2);
    assert_eq!(column(&done["skipped"], "reason"), ["kept"]);
}

#[test]
fn a_file_that_could_not_be_filed_does_not_keep_out_another_with_the_same_text() {
    let mut f = Fixture::new();
    let folder = f.dir.path().join("Old notes");
    write(&folder, "A/First.md", NIGHT);
    write(&folder, "Second.md", NIGHT);
    write(&f.root(), "Old notes/A", "a file where a folder is needed");
    let done = imported(&mut f, &folder);
    assert_eq!(column(&done["documents"], "source"), ["Second.md"]);
    assert_eq!(column(&done["skipped"], "source"), ["A/First.md"]);
}

#[test]
fn an_import_takes_a_destination_topics_tags_and_a_kind_for_everything_in_it() {
    let mut f = Fixture::new();
    let folder = notes(&f);
    let done = f.ok(
        "import",
        json!({
            "folder": folder, "confirmed": true, "destination": "Astronomy/2026",
            "topics": ["Star Club"], "tags": ["old"], "kind": "memo",
        }),
    );
    assert_eq!(
        column(&done["documents"], "relative_path"),
        ["Astronomy/2026/Night.md", "Astronomy/2026/guides/Lamp.md"]
    );
    let found = f.ok(
        "search",
        json!({ "filters": { "topic": "Star Club", "tag": "old" } }),
    );
    assert_eq!(references(&found).len(), 2);
    let kinds: Vec<Value> = column(&done["documents"], "reference")
        .into_iter()
        .map(|r| f.ok("read", json!({ "reference": r }))["classification"]["kind"]["value"].clone())
        .collect();
    assert_eq!(kinds, ["memo", "guide"]);
}

#[test]
fn an_import_never_replaces_a_document_of_the_same_name() {
    let mut f = Fixture::new();
    let folder = notes(&f);
    let kept = f.save(
        "k",
        "# Night\n\nAnother one.\n",
        json!({ "destination": "Old notes/Night.md" }),
    );
    let preview = f.ok("import", json!({ "folder": folder }));
    let done = imported(&mut f, &folder);
    assert!(f.read_file(&kept).contains("Another one."));
    let paths = column(&done["documents"], "relative_path");
    assert_eq!(
        paths,
        ["Old notes 2/Night.md", "Old notes 2/guides/Lamp.md"]
    );
    assert_eq!(paths, column(&preview["documents"], "relative_path"));
}

#[test]
fn a_link_never_leads_from_an_imported_document_to_one_that_had_the_name_before() {
    let mut f = Fixture::new();
    let folder = notes(&f);
    f.save(
        "k",
        "# Lamp\n\nA street lamp.\n",
        json!({ "destination": "Old notes/guides/Lamp.md" }),
    );
    let done = imported(&mut f, &folder);
    let references = column(&done["documents"], "reference");
    let related = f.ok("related", json!({ "reference": references[0] }));
    assert_eq!(
        column(&related["links"], "reference"),
        [references[1].clone()]
    );
}

#[test]
fn a_preview_names_the_places_the_import_then_uses() {
    let mut f = Fixture::new();
    let folder = f.dir.path().join("Old notes");
    write(&folder, "A.md", "# A\n\nOne.\n");
    write(&folder, "A 2.md", "# A\n\nTwo.\n");
    f.save("k", "# A\n", json!({ "destination": "Old notes/A.md" }));
    let preview = f.ok("import", json!({ "folder": folder }));
    let done = imported(&mut f, &folder);
    assert_eq!(
        column(&preview["documents"], "relative_path"),
        column(&done["documents"], "relative_path")
    );
}

#[test]
fn an_imported_document_gets_a_reference_of_its_own() {
    let mut f = Fixture::new();
    let saved = f.save("s", "# First\n\nOne.\n", json!({}));
    let folder = f.dir.path().join("Copies");
    let copy = f.read_file(&saved).replace("One.", "Two.");
    write(&folder, "First.md", copy);
    let done = imported(&mut f, &folder);
    assert_ne!(done["documents"][0]["reference"], saved["reference"]);
}

#[test]
fn what_is_hidden_or_not_markdown_is_passed_over_and_what_cannot_be_read_is_named() {
    let mut f = Fixture::new();
    let folder = notes(&f);
    write(&folder, ".trash/Gone.md", "# Gone\n");
    write(&folder, "photo.png", "x");
    write(&folder, "Broken.md", [0xff, 0xfe, 0x00]);
    let done = imported(&mut f, &folder);
    assert_eq!(done["documents"].as_array().unwrap().len(), 2);
    assert_eq!(
        done["skipped"],
        json!([{ "source": "Broken.md", "reason": "unreadable" }])
    );
}

#[test]
fn a_folder_that_is_missing_relative_or_overlaps_the_archive_is_refused() {
    let mut f = Fixture::new();
    f.save("s", "# First\n\nOne.\n", json!({}));
    let folders = [
        f.dir.path().join("Missing"),
        PathBuf::from("Old notes"),
        f.root(),
        f.root().join("Inbox"),
        f.dir.path().to_path_buf(),
    ];
    for folder in folders {
        let request = json!({ "folder": folder, "confirmed": true });
        assert_eq!(f.error_code("import", request), "invalid_folder");
    }
    assert_eq!(count(&mut f), 1);
}

#[test]
fn repeating_an_import_with_its_key_returns_the_first_answer() {
    let mut f = Fixture::new();
    let folder = notes(&f);
    let request = json!({ "key": "i", "folder": folder, "confirmed": true });
    let first = f.ok("import", request.clone());
    let again = f.ok("import", request);
    assert_eq!(again["repeat"], true);
    assert_eq!(again["documents"], first["documents"]);
}
