use super::fixture::*;
use serde_json::{Value, json};

fn remove(f: &mut Fixture, saved: &Value) -> Value {
    f.ok(
        "remove",
        json!({ "reference": saved["reference"], "version": saved["version"] }),
    )
}

fn plain(f: &mut Fixture, path: &str, text: &str) -> Value {
    std::fs::write(f.root().join(path), text).unwrap();
    f.ok("refresh", json!({}));
    f.ok("read", json!({ "path": path }))
}

#[test]
fn a_removal_without_a_version_previews_affected_links_and_changes_nothing() {
    let mut f = Fixture::new();
    let guide = f.save("g", "# Field guide\n\nBody.\n", json!({}));
    let index = f.save("i", "# Index\n\n[[Field guide]]\n", json!({}));
    let preview = f.ok("remove", json!({ "reference": guide["reference"] }));
    assert_eq!(preview["removed"], false);
    assert_eq!(preview["version"], guide["version"]);
    assert_eq!(
        preview["affected_links"][0]["reference"],
        index["reference"]
    );
    f.ok("read", json!({ "reference": guide["reference"] }));
    assert_eq!(f.ok("trash", json!({}))["documents"], json!([]));
}

#[test]
fn a_removed_document_leaves_results_and_waits_in_the_trash() {
    let mut f = Fixture::new();
    let guide = f.save("g", "# Field guide\n\nUse a dim red lamp.\n", json!({}));
    let text = f.read_file(&guide);
    let removed = remove(&mut f, &guide);
    assert_eq!(removed["removed"], true);
    assert_eq!(removed["outcome"], "applied");
    assert!(!f.root().join("Inbox/Field guide.md").exists());
    assert!(references(&f.ok("search", json!({ "query": "red lamp" }))).is_empty());
    assert_eq!(
        f.error_code("read", json!({ "reference": guide["reference"] })),
        "trashed"
    );
    let refreshed = f.ok("refresh", json!({}));
    assert_eq!(refreshed["added"], json!([]));
    let trash = f.ok("trash", json!({}));
    let entry = &trash["documents"][0];
    assert_eq!(entry["reference"], guide["reference"]);
    assert_eq!(entry["title"], "Field guide");
    assert_eq!(entry["relative_path"], "Inbox/Field guide.md");
    assert_eq!(entry["version"], guide["version"]);
    assert_eq!(entry["merged_into"], Value::Null);
    assert!(entry["trashed_at"].is_string());
    assert_eq!(f.read_file(entry), text);
}

#[test]
fn the_latest_removal_comes_first_in_the_trash() {
    let mut f = Fixture::new();
    let first = f.save("a", "# Zebra\n\nBody.\n", json!({}));
    let second = f.save("b", "# Aardvark\n\nBody.\n", json!({}));
    let third = f.save("c", "# Middle\n\nBody.\n", json!({}));
    for saved in [&first, &second, &third] {
        remove(&mut f, saved);
    }
    let trash = f.ok("trash", json!({}));
    let titles: Vec<&str> = trash["documents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["Middle", "Aardvark", "Zebra"]);
}

#[test]
fn a_removal_after_the_document_changed_is_stale() {
    let mut f = Fixture::new();
    let guide = f.save("g", "# Field guide\n\nBody.\n", json!({}));
    let path = guide["path"].as_str().unwrap().to_string();
    let edited = f.read_file(&guide) + "More.\n";
    std::fs::write(&path, &edited).unwrap();
    let response = remove(&mut f, &guide);
    assert_eq!(response["removed"], false);
    assert_eq!(response["outcome"], "stale");
    assert_eq!(
        response["current_version"],
        sha256_hex(edited.as_bytes()).as_str()
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);
}

#[test]
fn a_document_with_an_unreviewed_copy_is_not_removed() {
    let mut f = Fixture::new();
    let guide = f.save("g", "# Field guide\n\nBody.\n", json!({}));
    std::fs::write(f.root().join("Copy.md"), f.read_file(&guide)).unwrap();
    let code = f.error_code(
        "remove",
        json!({ "reference": guide["reference"], "version": guide["version"] }),
    );
    assert_eq!(code, "ambiguous_copy");
    assert!(f.root().join("Inbox/Field guide.md").exists());
}

#[test]
fn a_restored_document_returns_with_its_reference_text_and_choices() {
    let mut f = Fixture::new();
    let guide = f.save("g", "# Field guide\n\nUse a dim red lamp.\n", json!({}));
    f.ok(
        "classify",
        json!({ "reference": guide["reference"], "set": { "tags": ["kept"] } }),
    );
    remove(&mut f, &guide);
    let restored = f.ok("restore", json!({ "reference": guide["reference"] }));
    assert_eq!(restored["relative_path"], "Inbox/Field guide.md");
    assert_eq!(restored["version"], guide["version"]);
    let read = f.ok("read", json!({ "reference": guide["reference"] }));
    assert_eq!(read["classification"]["tags"][0]["value"], "kept");
    assert_eq!(
        references(&f.ok("search", json!({ "query": "red lamp" }))).len(),
        1
    );
    assert_eq!(f.ok("trash", json!({}))["documents"], json!([]));
}

#[test]
fn a_file_written_elsewhere_keeps_its_reference_and_bytes_through_the_trash() {
    let mut f = Fixture::new();
    let note = plain(&mut f, "Plain.md", "# Plain\n\nBody.\n");
    remove(&mut f, &note);
    f.ok("refresh", json!({}));
    f.ok("restore", json!({ "reference": note["reference"] }));
    f.ok("refresh", json!({}));
    let mut f = f.lose_index();
    let read = f.ok("read", json!({ "path": "Plain.md" }));
    assert_eq!(read["reference"], note["reference"]);
    assert_eq!(read["text"], "# Plain\n\nBody.\n");
}

#[test]
fn a_newcomer_at_the_path_of_a_trashed_document_stays_when_that_one_returns() {
    let mut f = Fixture::new();
    let note = plain(&mut f, "Plain.md", "# Plain\n\nBody.\n");
    remove(&mut f, &note);
    let newcomer = plain(&mut f, "Plain.md", "# Newcomer\n\nOther.\n");
    assert_ne!(newcomer["reference"], note["reference"]);
    let restored = f.ok("restore", json!({ "reference": note["reference"] }));
    assert_eq!(restored["relative_path"], "Plain 2.md");
    f.ok("refresh", json!({}));
    let read = f.ok("read", json!({ "path": "Plain.md" }));
    assert_eq!(read["reference"], newcomer["reference"]);
    let read = f.ok("read", json!({ "path": "Plain 2.md" }));
    assert_eq!(read["reference"], note["reference"]);
}

#[test]
fn a_document_can_be_restored_to_another_place_but_not_over_a_file() {
    let mut f = Fixture::new();
    let a = f.save("a", "# A\n\nBody.\n", json!({}));
    f.save("b", "# B\n\nBody.\n", json!({}));
    remove(&mut f, &a);
    let code = f.error_code(
        "restore",
        json!({ "reference": a["reference"], "destination": "Inbox/B.md" }),
    );
    assert_eq!(code, "invalid_destination");
    let restored = f.ok(
        "restore",
        json!({ "reference": a["reference"], "destination": "Notes/" }),
    );
    assert_eq!(restored["relative_path"], "Notes/A.md");
}

#[test]
fn only_documents_in_the_trash_can_be_restored_or_purged() {
    let mut f = Fixture::new();
    let a = f.save("a", "# A\n\nBody.\n", json!({}));
    let b = f.save("b", "# B\n\nBody.\n", json!({}));
    remove(&mut f, &b);
    assert_eq!(
        f.error_code("restore", json!({ "reference": a["reference"] })),
        "not_in_trash"
    );
    assert_eq!(
        f.error_code(
            "purge",
            json!({ "references": [b["reference"], a["reference"]] })
        ),
        "not_in_trash"
    );
    assert_eq!(
        f.ok("trash", json!({}))["documents"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    f.ok("read", json!({ "reference": a["reference"] }));
}

#[test]
fn purging_erases_only_the_named_documents() {
    let mut f = Fixture::new();
    let a = f.save("a", "# A\n\nBody.\n", json!({}));
    let b = f.save("b", "# B\n\nBody.\n", json!({}));
    remove(&mut f, &a);
    remove(&mut f, &b);
    let file = f.ok("trash", json!({}))["documents"][1]["path"]
        .as_str()
        .unwrap()
        .to_string();
    let purged = f.ok("purge", json!({ "references": [a["reference"]] }));
    assert_eq!(purged["purged"], json!([a["reference"]]));
    assert!(!std::path::Path::new(&file).exists());
    let left = f.ok("trash", json!({}));
    assert_eq!(left["documents"].as_array().unwrap().len(), 1);
    assert_eq!(left["documents"][0]["reference"], b["reference"]);
    assert_eq!(
        f.error_code("read", json!({ "reference": a["reference"] })),
        "removed"
    );
    let mut f = f.lose_index();
    assert_eq!(
        f.error_code("read", json!({ "reference": a["reference"] })),
        "removed"
    );
}

#[test]
fn a_purge_must_name_what_it_erases() {
    let mut f = Fixture::new();
    assert_eq!(f.error_code("purge", json!({})), "malformed_request");
}

#[test]
fn an_identity_written_by_hand_cannot_lead_the_trash_out_of_its_folder() {
    let mut f = Fixture::new();
    let note = plain(
        &mut f,
        "Odd.md",
        "---\nakasha-id: ../../../escaped\n---\n# Odd\n\nBody.\n",
    );
    remove(&mut f, &note);
    let entry = f.ok("trash", json!({}))["documents"][0].clone();
    assert_eq!(entry["reference"], note["reference"]);
    let file = std::path::PathBuf::from(entry["path"].as_str().unwrap());
    assert!(
        file.canonicalize()
            .unwrap()
            .starts_with(f.root().join(".akasha/trash").canonicalize().unwrap())
    );
    f.ok("restore", json!({ "reference": note["reference"] }));
    assert!(f.root().join("Odd.md").exists());
}

#[test]
fn repeating_a_removal_with_its_key_changes_nothing_again() {
    let mut f = Fixture::new();
    let a = f.save("a", "# A\n\nBody.\n", json!({}));
    let request = json!({ "key": "r", "reference": a["reference"], "version": a["version"] });
    f.ok("remove", request.clone());
    f.ok("restore", json!({ "reference": a["reference"] }));
    let again = f.ok("remove", request);
    assert_eq!(again["repeat"], true);
    f.ok("read", json!({ "reference": a["reference"] }));
}

#[test]
fn purging_also_erases_the_text_kept_from_revisions() {
    let mut f = Fixture::new();
    let a = f.save("a", "# A\n\nBody.\n", json!({}));
    let revise =
        json!({ "reference": a["reference"], "version": a["version"], "text": "# A\n\nNew.\n" });
    let revised = f.ok("revise", revise.clone());
    let stale = f.ok("revise", revise);
    remove(&mut f, &revised);
    f.ok("purge", json!({ "references": [a["reference"]] }));
    assert_eq!(
        f.error_code("read", json!({ "reference": stale["proposal"] })),
        "unknown_reference"
    );
}
