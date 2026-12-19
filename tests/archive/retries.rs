use super::fixture::*;
use serde_json::json;

#[test]
fn repeating_a_save_with_the_same_key_returns_the_same_document_without_a_copy() {
    let mut f = Fixture::new();
    let first = f.save("k1", "# Note\n\nBody.\n", json!({}));
    let again = f.save("k1", "# Note\n\nBody.\n", json!({}));
    assert_eq!(again["reference"], first["reference"]);
    assert_eq!(again["repeat"], true);
    assert!(!f.root().join("Inbox/Note 2.md").exists());
}

#[test]
fn reusing_a_key_with_different_input_is_refused() {
    let mut f = Fixture::new();
    f.save("k1", "# Note\n\nBody.\n", json!({}));
    assert_eq!(
        f.error_code("save", json!({ "key": "k1", "text": "# Other\n" })),
        "key_reused"
    );
}

#[test]
fn a_repeated_save_reports_the_current_path_after_a_move() {
    let mut f = Fixture::new();
    let first = f.save("k1", "# Note\n\nBody.\n", json!({}));
    let preview = f.ok(
        "move",
        json!({ "reference": first["reference"], "destination": "Kept/Note.md" }),
    );
    f.ok(
        "move",
        json!({
            "reference": first["reference"],
            "destination": "Kept/Note.md",
            "version": preview["version"],
        }),
    );
    let again = f.save("k1", "# Note\n\nBody.\n", json!({}));
    assert_eq!(f.relative(&again), "Kept/Note.md");
}

#[test]
fn repeating_a_revision_with_its_key_returns_the_first_outcome_and_writes_nothing_again() {
    let mut f = Fixture::new();
    let saved = f.save("k1", "# Note\n\nOne.\n", json!({}));
    let request = json!({
        "key": "r1",
        "reference": saved["reference"],
        "version": saved["version"],
        "passage": { "old": "One.", "new": "Two." },
    });
    let first = f.ok("revise", request.clone());
    let bytes = f.read_file(&saved);
    let again = f.ok("revise", request);
    assert_eq!(again["outcome"], "applied");
    assert_eq!(again["version"], first["version"]);
    assert_eq!(again["repeat"], true);
    assert_eq!(f.read_file(&saved), bytes);
}

#[test]
fn receipts_survive_reopening_the_archive() {
    let mut f = Fixture::new();
    let first = f.save("k1", "# Note\n\nBody.\n", json!({}));
    f.reopen();
    let again = f.save("k1", "# Note\n\nBody.\n", json!({}));
    assert_eq!(again["reference"], first["reference"]);
}

#[test]
fn the_key_of_a_refused_save_can_carry_a_corrected_request() {
    let mut f = Fixture::new();
    let refused = json!({ "key": "k", "text": "# Note\n", "destination": "../Note.md" });
    assert_eq!(f.error_code("save", refused), "invalid_destination");
    let saved = f.save("k", "# Note\n", json!({ "destination": "Note.md" }));
    assert_eq!(saved["repeat"], false);
    assert_eq!(f.relative(&saved), "Note.md");
}
