use super::fixture::*;
use serde_json::json;

#[test]
fn a_move_without_a_version_previews_affected_links_and_changes_nothing() {
    let mut f = Fixture::new();
    let guide = f.save(
        "g",
        "# Field guide\n\nBody.\n",
        json!({ "topics": ["Star Club"] }),
    );
    let index = f.save(
        "i",
        "# Index\n\n[guide](../Topics/Star%20Club/Field%20guide.md)\n",
        json!({ "destination": "Lists/Index.md" }),
    );
    let preview = f.ok(
        "move",
        json!({ "reference": guide["reference"], "destination": "Guides/Field guide.md" }),
    );
    assert_eq!(preview["moved"], false);
    assert_eq!(preview["version"], guide["version"]);
    assert_eq!(
        preview["affected_links"][0]["reference"],
        index["reference"]
    );
    assert!(f.root().join("Topics/Star Club/Field guide.md").exists());
}

#[test]
fn a_move_with_the_previewed_version_moves_the_file_and_keeps_its_reference() {
    let mut f = Fixture::new();
    let guide = f.save("g", "# Field guide\n\nUse a dim red lamp.\n", json!({}));
    let moved = f.ok(
        "move",
        json!({
            "reference": guide["reference"],
            "destination": "Guides/",
            "version": guide["version"],
        }),
    );
    assert_eq!(moved["moved"], true);
    assert_eq!(moved["relative_path"], "Guides/Field guide.md");
    assert!(!f.root().join("Inbox/Field guide.md").exists());
    let read = f.ok("read", json!({ "reference": guide["reference"] }));
    assert_eq!(read["relative_path"], "Guides/Field guide.md");
    let found = f.ok("search", json!({ "query": "red lamp" }));
    assert_eq!(
        found["results"][0]["relative_path"],
        "Guides/Field guide.md"
    );
}

#[test]
fn a_move_after_the_document_changed_is_stale() {
    let mut f = Fixture::new();
    let guide = f.save("g", "# Field guide\n\nBody.\n", json!({}));
    let path = guide["path"].as_str().unwrap().to_string();
    std::fs::write(&path, f.read_file(&guide) + "More.\n").unwrap();
    let response = f.ok(
        "move",
        json!({ "reference": guide["reference"], "destination": "Guides/", "version": guide["version"] }),
    );
    assert_eq!(response["outcome"], "stale");
    assert!(std::path::Path::new(&path).exists());
}

#[test]
fn a_move_onto_an_existing_file_is_refused() {
    let mut f = Fixture::new();
    let a = f.save("a", "# A\n\nBody.\n", json!({}));
    f.save("b", "# B\n\nBody.\n", json!({}));
    let code = f.error_code(
        "move",
        json!({ "reference": a["reference"], "destination": "Inbox/B.md", "version": a["version"] }),
    );
    assert_eq!(code, "invalid_destination");
}

#[test]
fn a_move_to_a_name_that_is_not_markdown_is_refused() {
    let mut f = Fixture::new();
    let a = f.save("a", "# A\n\nBody.\n", json!({}));
    let code = f.error_code(
        "move",
        json!({ "reference": a["reference"], "destination": "Inbox/A.txt", "version": a["version"] }),
    );
    assert_eq!(code, "invalid_destination");
}

#[test]
fn a_file_written_elsewhere_keeps_its_reference_and_choices_after_archive_moves_it() {
    let mut f = Fixture::new();
    std::fs::create_dir_all(f.root().join("Notes")).unwrap();
    std::fs::write(f.root().join("Notes/Plain.md"), "# Plain\n\nBody.\n").unwrap();
    f.ok("refresh", json!({}));
    let plain = f.ok("read", json!({ "path": "Notes/Plain.md" }));
    f.ok(
        "classify",
        json!({ "reference": plain["reference"], "set": { "tags": ["kept"] } }),
    );
    f.ok(
        "move",
        json!({ "reference": plain["reference"], "destination": "Moved.md", "version": plain["version"] }),
    );
    f.ok("refresh", json!({}));
    let read = f.ok("read", json!({ "reference": plain["reference"] }));
    assert_eq!(read["relative_path"], "Moved.md");
    assert_eq!(read["classification"]["tags"][0]["value"], "kept");
    assert_eq!(read["text"], "# Plain\n\nBody.\n");
}

#[test]
fn a_new_file_at_the_old_path_of_a_moved_plain_file_is_its_own_document() {
    let mut f = Fixture::new();
    std::fs::write(f.root().join("Plain.md"), "# Plain\n\nBody.\n").unwrap();
    f.ok("refresh", json!({}));
    let plain = f.ok("read", json!({ "path": "Plain.md" }));
    f.ok(
        "move",
        json!({ "reference": plain["reference"], "destination": "Moved.md", "version": plain["version"] }),
    );
    std::fs::write(f.root().join("Plain.md"), "# Newcomer\n\nOther.\n").unwrap();
    let refreshed = f.ok("refresh", json!({}));
    assert!(
        refreshed["ambiguous"].as_array().unwrap().is_empty(),
        "{refreshed}"
    );
    let newcomer = f.ok("read", json!({ "path": "Plain.md" }));
    assert_ne!(newcomer["reference"], plain["reference"]);
    let moved = f.ok("read", json!({ "reference": plain["reference"] }));
    assert_eq!(moved["relative_path"], "Moved.md");
}

#[test]
fn a_newcomer_at_a_vacated_path_keeps_its_own_reference_after_the_original_is_removed() {
    let mut f = Fixture::new();
    std::fs::write(f.root().join("Plain.md"), "# Plain\n\nBody.\n").unwrap();
    f.ok("refresh", json!({}));
    let plain = f.ok("read", json!({ "path": "Plain.md" }));
    f.ok(
        "classify",
        json!({ "reference": plain["reference"], "set": { "tags": ["original-only"] } }),
    );
    f.ok(
        "move",
        json!({ "reference": plain["reference"], "destination": "Moved.md", "version": plain["version"] }),
    );
    std::fs::write(f.root().join("Plain.md"), "# Newcomer\n\nOther.\n").unwrap();
    f.ok("refresh", json!({}));
    let before = f.ok("read", json!({ "path": "Plain.md" }))["reference"].clone();
    std::fs::remove_file(f.root().join("Moved.md")).unwrap();
    f.ok("refresh", json!({}));
    f.ok("refresh", json!({}));
    let after = f.ok("read", json!({ "path": "Plain.md" }));
    assert_eq!(after["reference"], before);
    assert_ne!(after["reference"], plain["reference"]);
    assert!(
        after["classification"]["tags"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn every_newcomer_at_a_reused_path_is_its_own_document() {
    let mut f = Fixture::new();
    let mut references = Vec::new();
    for (i, target) in ["First.md", "Second.md"].iter().enumerate() {
        std::fs::write(
            f.root().join("Plain.md"),
            format!("# Plain {i}\n\nBody {i}.\n"),
        )
        .unwrap();
        f.ok("refresh", json!({}));
        let plain = f.ok("read", json!({ "path": "Plain.md" }));
        references.push(plain["reference"].clone());
        f.ok(
            "move",
            json!({ "reference": plain["reference"], "destination": target, "version": plain["version"] }),
        );
    }
    std::fs::write(f.root().join("Plain.md"), "# Plain 2\n\nBody 2.\n").unwrap();
    let refreshed = f.ok("refresh", json!({}));
    assert!(
        refreshed["ambiguous"].as_array().unwrap().is_empty(),
        "{refreshed}"
    );
    let third = f.ok("read", json!({ "path": "Plain.md" }));
    assert!(!references.contains(&third["reference"]));
}
