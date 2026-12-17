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
