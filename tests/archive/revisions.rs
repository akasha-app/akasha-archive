use super::fixture::*;
use serde_json::json;

fn guide(f: &mut Fixture) -> serde_json::Value {
    f.save(
        "k1",
        "# Field guide\n\nUse a dim red lamp.\n\nKeep the lamp low.\n",
        json!({ "topics": ["Star Club"] }),
    )
}

#[test]
fn a_revision_against_the_current_version_replaces_the_file() {
    let mut f = Fixture::new();
    let saved = guide(&mut f);
    let revised = f.ok(
        "revise",
        json!({
            "reference": saved["reference"],
            "version": saved["version"],
            "text": "# Field guide\n\nUse a dim red torch.\n",
        }),
    );
    assert_eq!(revised["outcome"], "applied");
    let file = f.read_file(&saved);
    assert!(file.contains("red torch"), "{file}");
    let bytes = std::fs::read(saved["path"].as_str().unwrap()).unwrap();
    assert_eq!(revised["version"], sha256_hex(&bytes));
}

#[test]
fn a_whole_text_revision_keeps_the_identity_and_front_matter() {
    let mut f = Fixture::new();
    let saved = guide(&mut f);
    f.ok(
        "revise",
        json!({
            "reference": saved["reference"],
            "version": saved["version"],
            "text": "# Field guide\n\nRewritten.\n",
        }),
    );
    let read = f.ok("read", json!({ "reference": saved["reference"] }));
    assert_eq!(read["reference"], saved["reference"]);
    assert!(read["text"].as_str().unwrap().contains(&format!(
        "akasha-id: {}",
        saved["reference"].as_str().unwrap()
    )));
}

#[test]
fn a_passage_revision_replaces_only_that_passage() {
    let mut f = Fixture::new();
    let saved = guide(&mut f);
    let revised = f.ok(
        "revise",
        json!({
            "reference": saved["reference"],
            "version": saved["version"],
            "passage": { "old": "dim red lamp", "new": "dim red torch" },
        }),
    );
    assert_eq!(revised["outcome"], "applied");
    let file = f.read_file(&saved);
    assert!(file.contains("Use a dim red torch."), "{file}");
    assert!(file.contains("Keep the lamp low."), "{file}");
}

#[test]
fn a_passage_that_is_missing_or_repeated_fails_and_writes_nothing() {
    let mut f = Fixture::new();
    let saved = guide(&mut f);
    let before = f.read_file(&saved);
    let missing = f.error_code(
        "revise",
        json!({
            "reference": saved["reference"],
            "version": saved["version"],
            "passage": { "old": "blue lamp", "new": "x" },
        }),
    );
    let repeated = f.error_code(
        "revise",
        json!({
            "reference": saved["reference"],
            "version": saved["version"],
            "passage": { "old": "lamp", "new": "x" },
        }),
    );
    assert_eq!(missing, "passage_missing");
    assert_eq!(repeated, "passage_not_unique");
    assert_eq!(f.read_file(&saved), before);
}

#[test]
fn a_revision_against_an_outdated_version_is_stale_and_keeps_the_proposal() {
    let mut f = Fixture::new();
    let saved = guide(&mut f);
    let path = saved["path"].as_str().unwrap().to_string();
    let edited = f.read_file(&saved).replace("Keep", "Hold");
    std::fs::write(&path, &edited).unwrap();
    let response = f.ok(
        "revise",
        json!({
            "reference": saved["reference"],
            "version": saved["version"],
            "text": "# Field guide\n\nMine.\n",
        }),
    );
    assert_eq!(response["outcome"], "stale");
    assert_eq!(response["current_version"], sha256_hex(edited.as_bytes()));
    assert!(response["proposal"].is_string());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);
}

#[test]
fn a_caller_that_read_the_file_directly_can_revise_with_the_hash_it_computed() {
    let mut f = Fixture::new();
    let saved = guide(&mut f);
    let bytes = std::fs::read(saved["path"].as_str().unwrap()).unwrap();
    let revised = f.ok(
        "revise",
        json!({
            "reference": saved["reference"],
            "version": sha256_hex(&bytes),
            "passage": { "old": "Keep the lamp low.", "new": "Keep it low." },
        }),
    );
    assert_eq!(revised["outcome"], "applied");
}

#[test]
fn read_returns_the_bytes_the_last_revision_replaced() {
    let mut f = Fixture::new();
    let saved = guide(&mut f);
    let before = f.read_file(&saved);
    f.ok(
        "revise",
        json!({
            "reference": saved["reference"],
            "version": saved["version"],
            "passage": { "old": "dim", "new": "faint" },
        }),
    );
    let read = f.ok("read", json!({ "reference": saved["reference"] }));
    assert_eq!(read["replaced"], before);
}

#[test]
fn a_revised_document_is_found_by_its_new_words_and_not_its_old_ones() {
    let mut f = Fixture::new();
    let saved = guide(&mut f);
    f.ok(
        "revise",
        json!({
            "reference": saved["reference"],
            "version": saved["version"],
            "passage": { "old": "dim red lamp", "new": "shaded torch" },
        }),
    );
    assert_eq!(
        references(&f.ok("search", json!({ "query": "shaded torch" }))).len(),
        1
    );
    assert!(references(&f.ok("search", json!({ "query": "dim red" }))).is_empty());
}

#[test]
fn a_passage_revision_cannot_change_the_identity() {
    let mut f = Fixture::new();
    let saved = guide(&mut f);
    let reference = saved["reference"].as_str().unwrap().to_string();
    f.ok(
        "revise",
        json!({
            "reference": reference,
            "version": saved["version"],
            "passage": { "old": reference, "new": "another" },
        }),
    );
    f.ok("refresh", json!({}));
    let read = f.ok("read", json!({ "reference": reference }));
    assert!(
        read["text"]
            .as_str()
            .unwrap()
            .contains(&format!("akasha-id: {reference}"))
    );
}

#[test]
fn a_whole_text_revision_with_its_own_front_matter_keeps_the_existing_metadata() {
    let mut f = Fixture::new();
    let saved = f.save(
        "k1",
        "---\nauthor: Mina\n---\n# Frost\n\nCold.\n",
        json!({ "date": "2026-12-12", "kind": "diary" }),
    );
    f.ok(
        "revise",
        json!({
            "reference": saved["reference"],
            "version": saved["version"],
            "text": "---\ntitle: Frost\n---\n# Frost\n\nColder.\n",
        }),
    );
    let read = f.ok("read", json!({ "reference": saved["reference"] }));
    let text = read["text"].as_str().unwrap();
    assert!(text.contains("author: Mina"), "{text}");
    assert!(text.contains("title: Frost"), "{text}");
    assert!(text.contains("Colder."), "{text}");
    assert_eq!(read["classification"]["date"]["value"], "2026-12-12");
    assert_eq!(read["classification"]["kind"]["value"], "diary");
}

#[test]
fn a_stale_proposal_can_be_read_by_the_reference_returned() {
    let mut f = Fixture::new();
    let saved = guide(&mut f);
    let path = saved["path"].as_str().unwrap().to_string();
    std::fs::write(&path, f.read_file(&saved).replace("Keep", "Hold")).unwrap();
    let stale = f.ok(
        "revise",
        json!({
            "reference": saved["reference"],
            "version": saved["version"],
            "text": "# Field guide\n\nMine.\n",
        }),
    );
    let proposal = f.ok("read", json!({ "reference": stale["proposal"] }));
    assert_eq!(proposal["document"], saved["reference"]);
    assert!(proposal["text"].as_str().unwrap().contains("Mine."));
}

#[test]
fn revising_to_empty_text_keeps_the_identity_and_metadata() {
    let mut f = Fixture::new();
    let saved = f.save("k1", "# Note\n\nBody.\n", json!({ "date": "2026-12-12" }));
    let revised = f.ok(
        "revise",
        json!({ "reference": saved["reference"], "version": saved["version"], "text": "" }),
    );
    assert_eq!(revised["outcome"], "applied");
    let read = f.ok("read", json!({ "reference": saved["reference"] }));
    assert_eq!(read["classification"]["date"]["value"], "2026-12-12");
}

#[test]
fn a_body_revision_keeps_metadata_that_spans_several_lines() {
    let mut f = Fixture::new();
    let saved = f.save(
        "k1",
        "---\nauthor:\n  name: Mina\nsummary: |\n  Important context\n---\n# Note\n\nBody.\n",
        json!({}),
    );
    f.ok(
        "revise",
        json!({ "reference": saved["reference"], "version": saved["version"], "text": "# New body\n" }),
    );
    let text = f.read_file(&saved);
    assert!(text.contains("author:\n  name: Mina\n"), "{text}");
    assert!(text.contains("summary: |\n  Important context\n"), "{text}");
    assert!(text.ends_with("---\n# New body\n"), "{text}");
}

#[test]
fn a_revision_cannot_add_classification_the_document_did_not_have() {
    let mut f = Fixture::new();
    let saved = f.save("k1", "# Note\n\nBody.\n", json!({}));
    f.ok(
        "revise",
        json!({
            "reference": saved["reference"],
            "version": saved["version"],
            "text": "---\ndate: 2026-12-01\nkind: diary\ntags: [injected]\n---\n# Note\n\nBody.\n",
        }),
    );
    let read = f.ok("read", json!({ "reference": saved["reference"] }));
    assert!(read["classification"]["date"].is_null());
    assert!(read["classification"]["kind"].is_null());
    assert!(
        read["classification"]["tags"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}
