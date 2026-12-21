use super::fixture::*;
use serde_json::{Value, json};
use std::path::Path;

const SECRET: &str = "plum-otter-4417";

fn find(f: &mut Fixture, text: &str) -> Value {
    f.ok("erase", json!({ "find": text }))
}

fn ids(found: &Value) -> Vec<String> {
    ids_in(found, |_| true)
}

fn ids_in(found: &Value, wanted: impl Fn(&str) -> bool) -> Vec<String> {
    found["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| wanted(item["in"].as_str().unwrap()))
        .map(|item| item["id"].as_str().unwrap().to_string())
        .collect()
}

fn erase_all(f: &mut Fixture, text: &str) -> Value {
    let found = find(f, text);
    f.ok("erase", json!({ "ids": ids(&found) }))
}

fn files_holding(dir: &Path, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                pending.push(path);
            } else if let Ok(bytes) = std::fs::read(&path)
                && bytes
                    .windows(text.len())
                    .any(|window| window == text.as_bytes())
            {
                found.push(path.to_string_lossy().into_owned());
            }
        }
    }
    found
}

#[test]
fn finding_names_what_holds_a_text_without_repeating_it() {
    let mut f = Fixture::new();
    let note = f.save(
        "n",
        &format!("# Router\n\nThe password is {SECRET}.\n"),
        json!({}),
    );
    f.save("o", "# Other\n\nNothing here.\n", json!({}));
    let found = find(&mut f, SECRET);
    let documents: Vec<&Value> = found["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["in"] == "document")
        .collect();
    assert_eq!(documents.len(), 1);
    assert_eq!(documents[0]["reference"], note["reference"]);
    assert_eq!(found["still_in"], json!([]));
    assert!(!found.to_string().contains(SECRET));
}

#[test]
fn erasing_cuts_the_text_out_and_leaves_the_rest_of_the_document() {
    let mut f = Fixture::new();
    let note = f.save(
        "n",
        &format!("# Router\n\nThe password is {SECRET}, or was {SECRET}.\n\nKeep this.\n"),
        json!({}),
    );
    let before = f.read_file(&note);
    let found = find(&mut f, SECRET);
    let erased = f.ok("erase", json!({ "ids": ids(&found) }));
    assert_eq!(erased, json!({ "erased": ids(&found), "unknown": [] }));
    assert_eq!(f.read_file(&note), before.replace(SECRET, ""));
    let read = f.ok("read", json!({ "reference": note["reference"] }));
    assert!(!read["text"].as_str().unwrap().contains(SECRET));
    assert_eq!(read["replaced"], Value::Null);
    assert!(references(&f.ok("search", json!({ "query": SECRET }))).is_empty());
    assert_eq!(
        references(&f.ok("search", json!({ "query": "Keep this" }))),
        [note["reference"].as_str().unwrap()]
    );
    assert_eq!(find(&mut f, SECRET)["items"], json!([]));
}

#[test]
fn a_cut_that_brings_the_text_together_again_takes_that_too() {
    let mut f = Fixture::new();
    let note = f.save("n", "# Joined\n\nab-ab-cdcd-x\n", json!({}));
    erase_all(&mut f, "ab-cd");
    assert!(!f.read_file(&note).contains("ab-cd"));
    assert!(f.read_file(&note).contains("\n\n-x\n"));
}

#[test]
fn nothing_of_an_erased_text_stays_on_disk() {
    let mut f = Fixture::new();
    let note = f.save(
        "n",
        &format!("# Router {SECRET}\n\nThe password is {SECRET}.\n"),
        json!({ "destination": "Home/router.md", "topics": ["Home"] }),
    );
    let revised = f.ok(
        "revise",
        json!({
            "key": "r",
            "reference": note["reference"],
            "version": note["version"],
            "passage": { "old": "The password", "new": format!("Still {SECRET}, the password") },
        }),
    );
    let stale = f.ok(
        "revise",
        json!({
            "reference": note["reference"],
            "version": note["version"],
            "text": format!("# Router\n\nA stale {SECRET}.\n"),
        }),
    );
    assert_eq!(stale["outcome"], "stale");
    let old = f.save(
        "o",
        &format!("# Old\n\nOnce {SECRET}.\n"),
        json!({ "topics": ["Home"] }),
    );
    f.ok(
        "remove",
        json!({ "reference": old["reference"], "version": old["version"] }),
    );
    f.ok("browse", json!({}));
    assert!(!files_holding(f.dir.path(), SECRET).is_empty());

    let found = find(&mut f, SECRET);
    let mut held: Vec<&str> = found["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["in"].as_str().unwrap())
        .collect();
    held.sort();
    held.dedup();
    assert_eq!(held, ["document", "proposal", "replaced", "retry", "trash"]);
    let erased = f.ok("erase", json!({ "ids": ids(&found) }));
    assert_eq!(erased["unknown"], json!([]));

    assert_eq!(files_holding(f.dir.path(), SECRET), Vec::<String>::new());
    assert_eq!(
        f.error_code("read", json!({ "reference": stale["proposal"] })),
        "unknown_reference"
    );
    assert!(revised["version"].is_string());
    let repeated = f.save(
        "n",
        &format!("# Router {SECRET}\n\nThe password is {SECRET}.\n"),
        json!({ "destination": "Home/router.md", "topics": ["Home"] }),
    );
    assert_ne!(repeated["repeat"], true);
}

#[test]
fn a_document_edited_after_it_was_found_is_left_alone() {
    let mut f = Fixture::new();
    let note = f.save("n", &format!("# Router\n\nIt is {SECRET}.\n"), json!({}));
    let found = find(&mut f, SECRET);
    let edited = format!("# Router\n\nIt is still {SECRET}.\n");
    std::fs::write(note["path"].as_str().unwrap(), &edited).unwrap();
    let documents = ids_in(&found, |place| place == "document");
    let erased = f.ok("erase", json!({ "ids": documents }));
    assert_eq!(erased, json!({ "erased": [], "unknown": documents }));
    assert_eq!(f.read_file(&note), edited);
}

#[test]
fn an_id_that_names_nothing_is_unknown() {
    let mut f = Fixture::new();
    let erased = f.ok(
        "erase",
        json!({ "ids": ["document:0:1+1:x", "retry:00", "odd"] }),
    );
    assert_eq!(
        erased,
        json!({ "erased": [], "unknown": ["document:0:1+1:x", "retry:00", "odd"] })
    );
}

#[test]
fn names_that_hold_the_text_are_named_and_left_as_they_are() {
    let mut f = Fixture::new();
    let note = f.save(
        "n",
        "# Plain\n\nBody.\n",
        json!({ "destination": format!("Wifi {SECRET}.md"), "tags": [format!("pw {SECRET}")] }),
    );
    let found = find(&mut f, SECRET);
    let kept_for_retries = found["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|item| item["in"] == "retry");
    assert!(kept_for_retries);
    assert_eq!(
        found["still_in"],
        json!([{ "in": "name", "reference": note["reference"] }])
    );
    assert!(!found.to_string().contains(SECRET));
    f.ok("erase", json!({ "ids": ids(&found) }));
    assert!(Path::new(note["path"].as_str().unwrap()).exists());
}

#[test]
fn an_erasure_must_name_a_text_or_ids() {
    let mut f = Fixture::new();
    assert_eq!(f.error_code("erase", json!({})), "malformed_request");
    assert_eq!(
        f.error_code("erase", json!({ "find": "" })),
        "malformed_request"
    );
    assert_eq!(
        f.error_code("erase", json!({ "ids": "x" })),
        "malformed_request"
    );
}

#[test]
fn every_file_in_a_trashed_folder_is_cut() {
    let mut f = Fixture::new();
    let note = f.save("n", &format!("# Note\n\nIt is {SECRET}.\n"), json!({}));
    f.ok(
        "remove",
        json!({ "reference": note["reference"], "version": note["version"] }),
    );
    let trashed = f.ok("trash", json!({}))["documents"][0]["path"]
        .as_str()
        .unwrap()
        .to_string();
    let copy = Path::new(&trashed).with_file_name("Note 2.md");
    std::fs::write(&copy, format!("# Note\n\nA copy: {SECRET}.\n")).unwrap();
    let found = find(&mut f, SECRET);
    assert_eq!(ids_in(&found, |place| place == "trash").len(), 2);
    f.ok("erase", json!({ "ids": ids(&found) }));
    assert_eq!(files_holding(f.dir.path(), SECRET), Vec::<String>::new());
}

#[test]
fn a_replaced_text_kept_anew_since_it_was_found_stays() {
    let mut f = Fixture::new();
    let note = f.save("n", &format!("# Note\n\nIt is {SECRET}.\n"), json!({}));
    let second = f.ok(
        "revise",
        json!({ "reference": note["reference"], "version": note["version"], "text": "# Note\n\nDraft two.\n" }),
    );
    let found = find(&mut f, SECRET);
    let replaced = ids_in(&found, |place| place == "replaced");
    assert_eq!(replaced.len(), 1);
    f.ok(
        "revise",
        json!({ "reference": note["reference"], "version": second["version"], "text": "# Note\n\nDraft three.\n" }),
    );
    let erased = f.ok("erase", json!({ "ids": replaced }));
    assert_eq!(erased["unknown"], json!(replaced));
    let read = f.ok("read", json!({ "reference": note["reference"] }));
    assert!(read["replaced"].as_str().unwrap().contains("Draft two."));
}

#[test]
fn the_names_of_request_fields_are_not_taken_for_the_text() {
    let mut f = Fixture::new();
    f.save("n", "# Plain\n\nNothing here.\n", json!({}));
    assert_eq!(find(&mut f, "text")["items"], json!([]));
    assert_eq!(find(&mut f, "reference")["items"], json!([]));
}

#[test]
fn a_proposal_whose_text_looks_like_json_is_searched_as_written() {
    let mut f = Fixture::new();
    std::fs::create_dir_all(f.root()).unwrap();
    std::fs::write(f.root().join("Plain.md"), "# Note\n\nBody.\n").unwrap();
    f.ok("refresh", json!({}));
    let note = f.ok("read", json!({ "path": "Plain.md" }));
    f.ok(
        "revise",
        json!({ "reference": note["reference"], "version": note["version"], "text": "# Note\n\nNew.\n" }),
    );
    let stale = f.ok(
        "revise",
        json!({ "reference": note["reference"], "version": note["version"], "text": format!("{{\"{SECRET}\": 1}}") }),
    );
    assert_eq!(stale["outcome"], "stale");
    let found = find(&mut f, SECRET);
    assert_eq!(ids_in(&found, |place| place == "proposal").len(), 1);
}

#[test]
fn a_name_the_document_had_before_it_moved_is_named() {
    let mut f = Fixture::new();
    let note = f.save(
        "n",
        "# Plain\n\nBody.\n",
        json!({ "destination": format!("Wifi {SECRET}.md") }),
    );
    let preview = f.ok(
        "move",
        json!({ "reference": note["reference"], "destination": "Plain.md" }),
    );
    f.ok(
        "move",
        json!({ "reference": note["reference"], "destination": "Plain.md", "version": preview["version"] }),
    );
    let found = find(&mut f, SECRET);
    assert_eq!(
        found["still_in"],
        json!([{ "in": "name", "reference": note["reference"] }])
    );
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_is_named_as_not_searched() {
    use std::os::unix::fs::PermissionsExt;
    let mut f = Fixture::new();
    let note = f.save("n", &format!("# Note\n\nIt is {SECRET}.\n"), json!({}));
    let path = note["path"].as_str().unwrap().to_string();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
    let found = find(&mut f, SECRET);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(
        ids_in(&found, |place| place == "document"),
        Vec::<String>::new()
    );
    assert_eq!(
        found["still_in"],
        json!([{ "in": "unreadable", "reference": note["reference"] }])
    );
}

#[test]
fn a_rejected_tag_that_holds_the_text_is_named() {
    let mut f = Fixture::new();
    let note = f.save("n", "# Plain\n\nBody.\n", json!({}));
    let tag = format!("pw {SECRET}");
    f.ok(
        "classify",
        json!({ "reference": note["reference"], "set": { "tags": [tag] } }),
    );
    f.ok(
        "decide",
        json!({ "verdict": "reject", "reference": note["reference"], "facet": "tags", "value": tag }),
    );
    let found = find(&mut f, SECRET);
    assert_eq!(
        found["still_in"],
        json!([{ "in": "name", "reference": note["reference"] }])
    );
}

#[cfg(unix)]
#[test]
fn a_document_in_the_trash_that_cannot_be_read_is_named_as_not_searched() {
    use std::os::unix::fs::PermissionsExt;
    let mut f = Fixture::new();
    let note = f.save("n", &format!("# Note\n\nIt is {SECRET}.\n"), json!({}));
    f.ok(
        "remove",
        json!({ "reference": note["reference"], "version": note["version"] }),
    );
    let trashed = f.ok("trash", json!({}))["documents"][0]["path"]
        .as_str()
        .unwrap()
        .to_string();
    std::fs::set_permissions(&trashed, std::fs::Permissions::from_mode(0o000)).unwrap();
    let found = f.call("erase", json!({ "find": SECRET }));
    std::fs::set_permissions(&trashed, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(
        found["still_in"],
        json!([{ "in": "unreadable", "reference": note["reference"] }]),
        "{found}"
    );
}

#[test]
fn a_page_moved_where_it_is_no_longer_written_is_cut_like_a_document() {
    let mut f = Fixture::new();
    f.save(
        "n",
        &format!("# Router {SECRET}\n\nBody.\n"),
        json!({ "destination": "Home/router.md", "topics": ["Home"] }),
    );
    f.ok("browse", json!({}));
    let backup = f.root().join("Browse/Backup");
    std::fs::create_dir_all(&backup).unwrap();
    std::fs::rename(
        f.root().join("Browse/Topics/Home.md"),
        backup.join("Home.md"),
    )
    .unwrap();
    erase_all(&mut f, SECRET);
    assert_eq!(files_holding(&f.root(), SECRET), Vec::<String>::new());
}

#[cfg(unix)]
#[test]
fn a_browsing_folder_that_cannot_be_read_does_not_stop_the_search() {
    use std::os::unix::fs::PermissionsExt;
    let mut f = Fixture::new();
    let note = f.save(
        "n",
        &format!("# Router\n\nIt is {SECRET}.\n"),
        json!({ "topics": ["Home"] }),
    );
    f.ok("browse", json!({}));
    let browse = f.root().join("Browse");
    std::fs::set_permissions(&browse, std::fs::Permissions::from_mode(0o000)).unwrap();
    let found = f.call("erase", json!({ "find": SECRET }));
    let erased = f.call("erase", json!({ "ids": ids(&found) }));
    std::fs::set_permissions(&browse, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(
        ids_in(&found, |place| place == "document").len(),
        1,
        "{found}"
    );
    assert_eq!(found["still_in"], json!([{ "in": "unreadable" }]));
    assert_eq!(erased["unknown"], json!([]), "{erased}");
    assert!(!f.read_file(&note).contains(SECRET));
}
