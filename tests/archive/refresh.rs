use super::fixture::*;
use serde_json::{Value, json};

fn listed(response: &Value, key: &str) -> Vec<String> {
    response[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["relative_path"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn refresh_reflects_a_direct_edit_without_touching_the_prose() {
    let mut f = Fixture::new();
    let saved = f.save(
        "d",
        "# First frost\n\nWe wrapped it in a scarf.\n",
        json!({}),
    );
    let path = saved["path"].as_str().unwrap().to_string();
    let edited = f.read_file(&saved).replace("scarf", "sleeve");
    std::fs::write(&path, &edited).unwrap();
    let refreshed = f.ok("refresh", json!({}));
    assert_eq!(listed(&refreshed, "changed"), vec!["Inbox/First frost.md"]);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);
    assert_eq!(
        references(&f.ok("search", json!({ "query": "sleeve" }))).len(),
        1
    );
    assert!(references(&f.ok("search", json!({ "query": "scarf" }))).is_empty());
}

#[test]
fn refresh_recognizes_a_move_made_outside_archive() {
    let mut f = Fixture::new();
    let saved = f.save("d", "# Note\n\nBody.\n", json!({}));
    std::fs::create_dir_all(f.root().join("Elsewhere")).unwrap();
    std::fs::rename(
        saved["path"].as_str().unwrap(),
        f.root().join("Elsewhere/Note.md"),
    )
    .unwrap();
    let refreshed = f.ok("refresh", json!({}));
    assert_eq!(listed(&refreshed, "moved"), vec!["Elsewhere/Note.md"]);
    let read = f.ok("read", json!({ "reference": saved["reference"] }));
    assert_eq!(read["relative_path"], "Elsewhere/Note.md");
}

#[test]
fn refresh_confirms_a_removal_when_the_folder_is_readable() {
    let mut f = Fixture::new();
    let saved = f.save("d", "# Note\n\nUnique words here.\n", json!({}));
    std::fs::remove_file(saved["path"].as_str().unwrap()).unwrap();
    let refreshed = f.ok("refresh", json!({}));
    assert_eq!(listed(&refreshed, "removed"), vec!["Inbox/Note.md"]);
    assert_eq!(
        f.error_code("read", json!({ "reference": saved["reference"] })),
        "removed"
    );
    assert!(references(&f.ok("search", json!({ "query": "Unique words" }))).is_empty());
}

#[test]
fn refresh_adds_files_written_by_other_tools() {
    let mut f = Fixture::new();
    std::fs::create_dir_all(f.root().join("Notes")).unwrap();
    std::fs::write(
        f.root().join("Notes/Plain.md"),
        "# Plain\n\nWritten in an editor.\n",
    )
    .unwrap();
    let refreshed = f.ok("refresh", json!({}));
    assert_eq!(listed(&refreshed, "added"), vec!["Notes/Plain.md"]);
    assert_eq!(
        std::fs::read_to_string(f.root().join("Notes/Plain.md")).unwrap(),
        "# Plain\n\nWritten in an editor.\n"
    );
    let found = f.ok("search", json!({ "query": "in an editor" }));
    assert_eq!(found["results"][0]["relative_path"], "Notes/Plain.md");
}

#[test]
fn two_copies_carrying_one_identity_are_reported_for_review() {
    let mut f = Fixture::new();
    let saved = f.save("d", "# Note\n\nBody.\n", json!({}));
    std::fs::copy(
        saved["path"].as_str().unwrap(),
        f.root().join("Inbox/Copy.md"),
    )
    .unwrap();
    let refreshed = f.ok("refresh", json!({}));
    assert_eq!(listed(&refreshed, "ambiguous"), vec!["Inbox/Copy.md"]);
    let read = f.ok("read", json!({ "reference": saved["reference"] }));
    assert_eq!(read["relative_path"], "Inbox/Note.md");
    f.ok(
        "decide",
        json!({ "original": saved["reference"], "copy": "Inbox/Copy.md", "verdict": "confirm" }),
    );
    let refreshed = f.ok("refresh", json!({}));
    assert!(listed(&refreshed, "ambiguous").is_empty());
    let copy = f.ok("read", json!({ "path": "Inbox/Copy.md" }));
    assert_ne!(copy["reference"], saved["reference"]);
}

#[test]
fn the_metadata_directory_is_not_indexed_as_records() {
    let mut f = Fixture::new();
    std::fs::create_dir_all(f.root().join(".akasha")).unwrap();
    std::fs::write(
        f.root().join(".akasha/notes.md"),
        "# Hidden\n\nsecret words\n",
    )
    .unwrap();
    f.ok("refresh", json!({}));
    assert!(references(&f.ok("search", json!({ "query": "secret words" }))).is_empty());
}

#[test]
fn losing_the_index_keeps_the_original_over_its_copy() {
    let mut f = Fixture::new();
    let saved = f.save("d", "# Zebra\n\nBody.\n", json!({}));
    std::fs::copy(
        saved["path"].as_str().unwrap(),
        f.root().join("Inbox/Aardvark.md"),
    )
    .unwrap();
    f.ok("refresh", json!({}));
    let index = f.ok("status", json!({}))["index_dir"]
        .as_str()
        .unwrap()
        .to_string();
    std::fs::remove_dir_all(&index).unwrap();
    f.reopen();
    let read = f.ok("read", json!({ "reference": saved["reference"] }));
    assert_eq!(read["relative_path"], "Inbox/Zebra.md");
}

#[test]
fn a_plain_file_removed_while_the_index_was_lost_does_not_pass_its_choices_on() {
    let mut f = Fixture::new();
    std::fs::write(f.root().join("Plain.md"), "# Plain\n\nBody.\n").unwrap();
    f.ok("refresh", json!({}));
    let plain = f.ok("read", json!({ "path": "Plain.md" }));
    f.ok(
        "classify",
        json!({ "reference": plain["reference"], "set": { "tags": ["original-only"] } }),
    );
    std::fs::remove_file(f.root().join("Plain.md")).unwrap();
    let index = f.ok("status", json!({}))["index_dir"]
        .as_str()
        .unwrap()
        .to_string();
    std::fs::remove_dir_all(&index).unwrap();
    f.reopen();
    std::fs::write(f.root().join("Plain.md"), "# Newcomer\n\nOther.\n").unwrap();
    f.ok("refresh", json!({}));
    let newcomer = f.ok("read", json!({ "path": "Plain.md" }));
    assert_ne!(newcomer["reference"], plain["reference"]);
    assert!(
        newcomer["classification"]["tags"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}
