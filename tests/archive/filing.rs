use super::fixture::*;
use serde_json::json;

#[test]
fn saving_without_hints_files_the_document_in_the_inbox_under_its_title() {
    let mut f = Fixture::new();
    let saved = f.save(
        "k1",
        "# Red light\n\nA red light blinked twice.\n",
        json!({}),
    );
    assert_eq!(f.relative(&saved), "Inbox/Red light.md");
}

#[test]
fn a_supplied_destination_wins_over_every_hint() {
    let mut f = Fixture::new();
    let saved = f.save(
        "k1",
        "# Notes\n\nBody.\n",
        json!({ "destination": "Projects/Notes.md", "topics": ["Star Club"] }),
    );
    assert_eq!(f.relative(&saved), "Projects/Notes.md");
}

#[test]
fn a_dated_diary_entry_is_filed_by_its_date() {
    let mut f = Fixture::new();
    let saved = f.save(
        "k1",
        "# First frost\n\nAt Star Club we wrapped the eyepiece in a scarf.\n",
        json!({ "date": "2026-12-12", "kind": "diary" }),
    );
    assert_eq!(
        f.relative(&saved),
        "Diary/2026/12/2026-12-12 First frost.md"
    );
}

#[test]
fn a_single_topic_hint_files_the_document_under_that_topic() {
    let mut f = Fixture::new();
    let saved = f.save(
        "k1",
        "# Field guide\n\nUse a dim red lamp.\n",
        json!({ "topics": ["Star Club"] }),
    );
    assert_eq!(f.relative(&saved), "Topics/Star Club/Field guide.md");
}

#[test]
fn several_topic_hints_leave_the_document_in_the_inbox() {
    let mut f = Fixture::new();
    let saved = f.save(
        "k1",
        "# Mixed\n\nBody.\n",
        json!({ "topics": ["Star Club", "Garden"] }),
    );
    assert_eq!(f.relative(&saved), "Inbox/Mixed.md");
}

#[test]
fn a_name_collision_keeps_the_existing_document_and_renames_the_newcomer() {
    let mut f = Fixture::new();
    let first = f.save("k1", "# Notes\n\nFirst.\n", json!({}));
    let second = f.save("k2", "# Notes\n\nSecond.\n", json!({}));
    assert_eq!(f.relative(&first), "Inbox/Notes.md");
    assert_eq!(f.relative(&second), "Inbox/Notes 2.md");
    assert!(f.read_file(&first).contains("First."));
}

#[test]
fn saving_preserves_the_prose_and_adds_only_an_identity_to_the_front_matter() {
    let mut f = Fixture::new();
    let prose = "# Field guide\n\n*Use* a dim red lamp.\n\n- keep it low\n";
    let saved = f.save("k1", prose, json!({}));
    let file = f.read_file(&saved);
    assert!(file.ends_with(prose), "{file}");
    assert!(file.starts_with("---\nakasha-id: "), "{file}");
}

#[test]
fn saving_keeps_existing_front_matter_fields() {
    let mut f = Fixture::new();
    let saved = f.save("k1", "---\nauthor: Mina\n---\n# Note\n\nBody.\n", json!({}));
    let file = f.read_file(&saved);
    assert!(file.contains("author: Mina"), "{file}");
    assert!(file.contains("akasha-id: "), "{file}");
}

#[test]
fn saving_reports_the_version_as_the_sha256_of_the_written_bytes() {
    let mut f = Fixture::new();
    let saved = f.save("k1", "# Note\n\nBody.\n", json!({}));
    let bytes = std::fs::read(saved["path"].as_str().unwrap()).unwrap();
    assert_eq!(saved["version"], sha256_hex(&bytes));
}

#[test]
fn saving_always_assigns_a_new_reference_even_when_the_text_carries_one() {
    let mut f = Fixture::new();
    let original = f.save("k1", "# Note\n\nBody.\n", json!({}));
    let copied = f.read_file(&original);
    let copy = f.save("k2", &copied, json!({}));
    assert_ne!(copy["reference"], original["reference"]);
    let read = f.ok("read", json!({ "reference": original["reference"] }));
    assert_eq!(read["path"], original["path"]);
}

#[test]
fn saving_reports_relative_links_that_do_not_resolve() {
    let mut f = Fixture::new();
    let saved = f.save(
        "k1",
        "# Kit\n\n![chart](images/chart.png) and [guide](../Topics/Field guide.md)\n",
        json!({}),
    );
    assert_eq!(
        saved["unresolved_links"],
        json!(["images/chart.png", "../Topics/Field guide.md"])
    );
}

#[test]
fn a_destination_that_escapes_the_archive_is_refused() {
    let mut f = Fixture::new();
    let code = f.error_code(
        "save",
        json!({ "key": "k1", "text": "x", "destination": "../outside.md" }),
    );
    assert_eq!(code, "invalid_destination");
}

#[test]
fn a_save_without_a_request_key_is_malformed() {
    let mut f = Fixture::new();
    assert_eq!(
        f.error_code("save", json!({ "text": "x" })),
        "malformed_request"
    );
}

#[test]
fn reading_by_path_or_reference_returns_the_same_document() {
    let mut f = Fixture::new();
    let saved = f.save("k1", "# Note\n\nBody.\n", json!({}));
    let by_reference = f.ok("read", json!({ "reference": saved["reference"] }));
    let by_path = f.ok("read", json!({ "path": f.relative(&saved) }));
    assert_eq!(by_reference["text"], by_path["text"]);
    assert_eq!(by_reference["version"], saved["version"]);
    assert_eq!(by_reference["reference"], by_path["reference"]);
}

#[test]
fn reading_an_unknown_reference_fails_without_echoing_text() {
    let mut f = Fixture::new();
    assert_eq!(
        f.error_code("read", json!({ "reference": "0000" })),
        "unknown_reference"
    );
}

#[test]
fn saved_text_is_searchable_when_the_call_returns() {
    let mut f = Fixture::new();
    let saved = f.save("k1", "# Field guide\n\nUse a dim red lamp.\n", json!({}));
    let found = f.ok("search", json!({ "query": "red lamp" }));
    assert_eq!(
        references(&found),
        vec![saved["reference"].as_str().unwrap()]
    );
}

#[test]
fn a_destination_whose_name_holds_a_backslash_is_refused() {
    let mut f = Fixture::new();
    let code = f.error_code(
        "save",
        json!({ "key": "k1", "text": "x", "destination": "x\\..\\..\\Outside.md" }),
    );
    assert_eq!(code, "invalid_destination");
    assert!(!f.dir.path().join("data/Outside.md").exists());
}

#[cfg(unix)]
#[test]
fn a_destination_through_a_link_that_leaves_the_archive_is_refused() {
    let mut f = Fixture::new();
    let outside = f.dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::create_dir_all(f.root()).unwrap();
    std::os::unix::fs::symlink(&outside, f.root().join("portal")).unwrap();
    let code = f.error_code(
        "save",
        json!({ "key": "k1", "text": "x", "destination": "portal/Outside.md" }),
    );
    assert_eq!(code, "invalid_destination");
    assert!(!outside.join("Outside.md").exists());
}

#[test]
fn a_destination_that_is_not_markdown_is_refused() {
    let mut f = Fixture::new();
    let code = f.error_code(
        "save",
        json!({ "key": "k1", "text": "x", "destination": "Notes/Note.txt" }),
    );
    assert_eq!(code, "invalid_destination");
}

#[test]
fn saving_keeps_the_date_and_kind_the_writer_put_in_the_front_matter() {
    let mut f = Fixture::new();
    let saved = f.save(
        "k1",
        "---\ndate: 2026-12-12\nkind: diary\n---\n# Frost\n\nCold.\n",
        json!({}),
    );
    let read = f.ok("read", json!({ "reference": saved["reference"] }));
    assert_eq!(read["classification"]["date"]["value"], "2026-12-12");
    assert_eq!(read["classification"]["kind"]["value"], "diary");
}

#[test]
fn reading_by_reference_follows_the_document_when_another_file_takes_its_old_path() {
    let mut f = Fixture::new();
    let saved = f.save("k1", "# Note\n\nFirst body.\n", json!({}));
    std::fs::create_dir_all(f.root().join("Elsewhere")).unwrap();
    std::fs::rename(
        saved["path"].as_str().unwrap(),
        f.root().join("Elsewhere/Note.md"),
    )
    .unwrap();
    std::fs::write(saved["path"].as_str().unwrap(), "# Other\n\nSecond body.\n").unwrap();
    let read = f.ok("read", json!({ "reference": saved["reference"] }));
    assert_eq!(read["relative_path"], "Elsewhere/Note.md");
    assert!(read["text"].as_str().unwrap().contains("First body."));
}

#[test]
fn a_topic_hint_that_is_an_alias_files_the_document_under_its_topic() {
    let mut f = Fixture::new();
    f.save(
        "g",
        "# Guide\n\nBody.\n",
        json!({ "topics": ["Star Club"] }),
    );
    f.ok(
        "decide",
        json!({ "alias": { "topic": "Star Club", "alias": "SC" }, "verdict": "confirm" }),
    );
    let one = f.save("a", "# One\n\nBody.\n", json!({ "topics": ["sc"] }));
    assert_eq!(f.relative(&one), "Topics/Star Club/One.md");
    let both = f.save(
        "b",
        "# Two\n\nBody.\n",
        json!({ "topics": ["Star Club", "SC"] }),
    );
    assert_eq!(f.relative(&both), "Topics/Star Club/Two.md");
    let found = f.ok("vocabulary", json!({}));
    assert_eq!(
        found["topics"],
        json!([{ "name": "Star Club", "aliases": ["SC"] }])
    );
}
