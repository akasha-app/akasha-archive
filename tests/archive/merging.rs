use super::fixture::*;
use serde_json::{Value, json};

fn pair_of_notes(f: &mut Fixture) -> (Value, Value) {
    let target = f.save(
        "t",
        "# Lamps\n\nUse a red lamp.\n",
        json!({ "tags": ["lamps"] }),
    );
    let source = f.save(
        "s",
        "# Batteries\n\nCarry two batteries.\n",
        json!({ "tags": ["power"], "topics": ["Star Club"] }),
    );
    (target, source)
}

fn merge(target: &Value, source: &Value) -> Value {
    json!({
        "reference": target["reference"],
        "version": target["version"],
        "text": "# Lamps\n\nUse a red lamp. Carry two batteries.\n",
        "sources": [{ "reference": source["reference"], "version": source["version"] }],
    })
}

fn values(read: &Value, facet: &str) -> Vec<String> {
    read["classification"][facet]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["value"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn a_merge_without_a_version_previews_and_changes_nothing() {
    let mut f = Fixture::new();
    let (target, source) = pair_of_notes(&mut f);
    let index = f.save("i", "# Index\n\n[[Batteries]]\n", json!({}));
    let preview = f.ok(
        "merge",
        json!({
            "reference": target["reference"],
            "sources": [{ "reference": source["reference"] }],
        }),
    );
    assert_eq!(preview["merged"], false);
    assert_eq!(preview["version"], target["version"]);
    assert_eq!(preview["sources"][0]["version"], source["version"]);
    assert_eq!(
        preview["sources"][0]["affected_links"][0]["reference"],
        index["reference"]
    );
    f.ok("read", json!({ "reference": source["reference"] }));
    assert_eq!(f.ok("trash", json!({}))["documents"], json!([]));
}

#[test]
fn a_merge_writes_the_callers_text_and_sets_the_sources_aside() {
    let mut f = Fixture::new();
    let (target, source) = pair_of_notes(&mut f);
    let merged = f.ok("merge", merge(&target, &source));
    assert_eq!(merged["merged"], true);
    assert_eq!(merged["outcome"], "applied");
    assert_eq!(merged["sources"][0]["reference"], source["reference"]);
    let read = f.ok("read", json!({ "reference": target["reference"] }));
    assert_eq!(read["version"], merged["version"]);
    assert!(
        read["text"]
            .as_str()
            .unwrap()
            .ends_with("# Lamps\n\nUse a red lamp. Carry two batteries.\n")
    );
    let found = f.ok("search", json!({ "query": "two batteries" }));
    assert_eq!(
        json!(references(&found)),
        json!([target["reference"].as_str().unwrap()])
    );
    let trash = f.ok("trash", json!({}));
    assert_eq!(trash["documents"][0]["reference"], source["reference"]);
    assert_eq!(trash["documents"][0]["merged_into"], target["reference"]);
}

#[test]
fn a_merge_without_text_keeps_the_target_as_it_is() {
    let mut f = Fixture::new();
    let (target, source) = pair_of_notes(&mut f);
    let mut request = merge(&target, &source);
    request.as_object_mut().unwrap().remove("text");
    let merged = f.ok("merge", request);
    assert_eq!(merged["outcome"], "applied");
    assert_eq!(merged["version"], target["version"]);
    assert!(!f.root().join("Topics/Star Club/Batteries.md").exists());
}

#[test]
fn the_reference_of_a_merged_document_leads_to_the_one_that_holds_its_text() {
    let mut f = Fixture::new();
    let (target, source) = pair_of_notes(&mut f);
    let merged = f.ok("merge", merge(&target, &source));
    let last = f.save("l", "# Equipment\n\nEverything.\n", json!({}));
    f.ok(
        "merge",
        json!({
            "reference": last["reference"],
            "version": last["version"],
            "sources": [{ "reference": target["reference"], "version": merged["version"] }],
        }),
    );
    f.ok("purge", json!({ "references": [source["reference"]] }));
    let mut f = f.lose_index();
    let read = f.ok("read", json!({ "reference": source["reference"] }));
    assert_eq!(read["reference"], last["reference"]);
}

#[test]
fn a_restored_source_answers_to_its_own_reference_again() {
    let mut f = Fixture::new();
    let (target, source) = pair_of_notes(&mut f);
    f.ok("merge", merge(&target, &source));
    f.ok("restore", json!({ "reference": source["reference"] }));
    let read = f.ok("read", json!({ "reference": source["reference"] }));
    assert_eq!(read["reference"], source["reference"]);
    assert_eq!(read["title"], "Batteries");
}

#[test]
fn a_merged_document_is_found_under_the_topics_and_tags_of_its_sources() {
    let mut f = Fixture::new();
    let (target, source) = pair_of_notes(&mut f);
    f.ok(
        "classify",
        json!({ "reference": source["reference"], "set": { "tags": ["chosen"] } }),
    );
    f.ok(
        "decide",
        json!({ "reference": target["reference"], "facet": "tags", "value": "power", "verdict": "reject" }),
    );
    f.ok("merge", merge(&target, &source));
    let read = f.ok("read", json!({ "reference": target["reference"] }));
    let mut tags = values(&read, "tags");
    tags.sort();
    assert_eq!(tags, ["chosen", "lamps"]);
    assert_eq!(values(&read, "topics"), ["Star Club"]);
}

#[test]
fn a_merged_document_is_suggested_beside_what_its_sources_were_related_to() {
    let mut f = Fixture::new();
    let (target, source) = pair_of_notes(&mut f);
    let friend = f.save("f", "# Friend\n\nBody.\n", json!({}));
    let refused = f.save("r", "# Refused\n\nBody.\n", json!({}));
    f.ok(
        "decide",
        json!({ "pair": [source["reference"], friend["reference"]], "verdict": "confirm" }),
    );
    f.ok(
        "decide",
        json!({ "pair": [source["reference"], refused["reference"]], "verdict": "reject" }),
    );
    f.ok("merge", merge(&target, &source));
    let related = f.ok("related", json!({ "reference": target["reference"] }));
    assert_eq!(related["suggested"].as_array().unwrap().len(), 1);
    assert_eq!(related["suggested"][0]["reference"], friend["reference"]);
}

#[test]
fn a_merge_is_stale_when_any_of_its_documents_changed() {
    for edited in ["target", "source"] {
        let mut f = Fixture::new();
        let (target, source) = pair_of_notes(&mut f);
        let changed = if edited == "target" { &target } else { &source };
        let path = changed["path"].as_str().unwrap().to_string();
        let text = f.read_file(changed) + "More.\n";
        std::fs::write(&path, &text).unwrap();
        let untouched = if edited == "target" { &source } else { &target };
        let before = f.read_file(untouched);
        let response = f.ok("merge", merge(&target, &source));
        assert_eq!(response["merged"], false, "{edited}");
        assert_eq!(response["outcome"], "stale", "{edited}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        assert_eq!(f.read_file(untouched), before);
        assert_eq!(f.ok("trash", json!({}))["documents"], json!([]));
        let proposal = f.ok("read", json!({ "reference": response["proposal"] }));
        assert!(
            proposal["text"]
                .as_str()
                .unwrap()
                .contains("Carry two batteries.")
        );
    }
}

#[test]
fn a_merge_needs_sources_other_than_its_target() {
    let mut f = Fixture::new();
    let (target, source) = pair_of_notes(&mut f);
    for sources in [
        json!([]),
        json!([{ "reference": target["reference"], "version": target["version"] }]),
        json!([{ "reference": source["reference"], "version": source["version"] },
               { "reference": source["reference"], "version": source["version"] }]),
        json!([{ "reference": source["reference"] }]),
    ] {
        let code = f.error_code(
            "merge",
            json!({ "reference": target["reference"], "version": target["version"], "sources": sources }),
        );
        assert_eq!(code, "malformed_request", "{sources}");
    }
    f.ok("read", json!({ "reference": source["reference"] }));
}

#[test]
fn the_reference_of_a_merged_document_cannot_remove_the_one_that_holds_its_text() {
    let mut f = Fixture::new();
    let (target, source) = pair_of_notes(&mut f);
    let merged = f.ok("merge", merge(&target, &source));
    let request = json!({ "reference": source["reference"], "version": merged["version"] });
    assert_eq!(f.error_code("remove", request.clone()), "trashed");
    f.ok("purge", json!({ "references": [source["reference"]] }));
    assert_eq!(f.error_code("remove", request), "removed");
    f.ok("read", json!({ "reference": target["reference"] }));
}

#[test]
fn a_quote_named_by_a_merged_reference_is_not_similar_to_itself() {
    let mut f = Fixture::new();
    let (target, source) = pair_of_notes(&mut f);
    f.ok("merge", merge(&target, &source));
    let quote = "Use a red lamp. Carry two batteries.";
    let found = f.ok("similar", json!({ "quote": quote }));
    assert_eq!(references(&found).len(), 1);
    let found = f.ok(
        "similar",
        json!({ "quote": quote, "reference": source["reference"] }),
    );
    assert!(references(&found).is_empty());
}
