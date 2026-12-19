use super::fixture::*;
use serde_json::{Value, json};

fn values(classification: &Value, facet: &str) -> Vec<String> {
    classification[facet]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["value"].as_str().unwrap().to_string())
        .collect()
}

fn sources(classification: &Value, facet: &str, value: &str) -> Vec<String> {
    classification[facet]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["value"] == value)
        .unwrap()["sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_string())
        .collect()
}

fn classification(f: &mut Fixture, reference: &Value) -> Value {
    f.ok("read", json!({ "reference": reference }))["classification"].clone()
}

#[test]
fn a_topic_supplied_at_intake_is_a_caller_suggestion() {
    let mut f = Fixture::new();
    let saved = f.save(
        "k",
        "# Guide\n\nBody.\n",
        json!({ "topics": ["Star Club"] }),
    );
    let c = classification(&mut f, &saved["reference"]);
    assert_eq!(values(&c, "topics"), vec!["Star Club"]);
    assert_eq!(sources(&c, "topics", "Star Club"), vec!["caller"]);
}

#[test]
fn a_known_topic_name_in_the_text_is_a_rule_match() {
    let mut f = Fixture::new();
    f.save(
        "g",
        "# Guide\n\nBody.\n",
        json!({ "topics": ["Star Club"] }),
    );
    let diary = f.save("d", "# First frost\n\nAt star club we met.\n", json!({}));
    let c = classification(&mut f, &diary["reference"]);
    assert_eq!(sources(&c, "topics", "Star Club"), vec!["rule"]);
}

#[test]
fn an_alias_connects_text_to_its_topic_after_it_is_confirmed() {
    let mut f = Fixture::new();
    f.save(
        "g",
        "# Guide\n\nBody.\n",
        json!({ "topics": ["Star Club"] }),
    );
    let note = f.save("n", "# Note\n\nThe SC crew met.\n", json!({}));
    let suggested = f.ok(
        "suggest",
        json!({ "alias": { "topic": "Star Club", "alias": "SC crew" } }),
    );
    assert!(values(&classification(&mut f, &note["reference"]), "topics").is_empty());
    f.ok(
        "decide",
        json!({ "suggestion": suggested["suggestions"][0]["id"], "verdict": "confirm" }),
    );
    assert_eq!(
        values(&classification(&mut f, &note["reference"]), "topics"),
        vec!["Star Club"]
    );
    let found = f.ok("vocabulary", json!({ "prefix": "star" }));
    assert_eq!(found["topics"][0]["name"], "Star Club");
    assert_eq!(found["topics"][0]["aliases"], json!(["SC crew"]));
}

#[test]
fn a_title_rule_adds_a_tag() {
    let mut f = Fixture::new();
    std::fs::create_dir_all(f.root().join(".akasha")).unwrap();
    std::fs::write(
        f.root().join(".akasha/rules.json"),
        r#"{"tags":[{"tag":"frost","title_contains":"frost"}]}"#,
    )
    .unwrap();
    f.reopen();
    let diary = f.save("d", "# First frost\n\nCold.\n", json!({}));
    let c = classification(&mut f, &diary["reference"]);
    assert_eq!(sources(&c, "tags", "frost"), vec!["rule"]);
}

#[test]
fn rejecting_a_tag_keeps_it_out_and_survives_refresh_and_index_loss() {
    let mut f = Fixture::new();
    let saved = f.save("k", "# Guide\n\nBody.\n", json!({ "tags": ["frost"] }));
    f.ok(
        "decide",
        json!({ "reference": saved["reference"], "facet": "tags", "value": "frost", "verdict": "reject" }),
    );
    assert!(values(&classification(&mut f, &saved["reference"]), "tags").is_empty());
    f.ok(
        "suggest",
        json!({ "reference": saved["reference"], "tags": ["frost"] }),
    );
    assert!(values(&classification(&mut f, &saved["reference"]), "tags").is_empty());
    let found = f.ok("search", json!({ "filters": { "tag": "frost" } }));
    assert!(references(&found).is_empty());
    let mut f = f.lose_index();
    f.ok("refresh", json!({}));
    assert!(values(&classification(&mut f, &saved["reference"]), "tags").is_empty());
}

#[test]
fn undoing_a_rejection_restores_the_inferred_value() {
    let mut f = Fixture::new();
    let saved = f.save("k", "# Guide\n\nBody.\n", json!({ "tags": ["frost"] }));
    let target = json!({ "reference": saved["reference"], "facet": "tags", "value": "frost" });
    let mut reject = target.clone();
    reject["verdict"] = json!("reject");
    f.ok("decide", reject);
    let mut undo = target;
    undo["verdict"] = json!("undo");
    f.ok("decide", undo);
    assert_eq!(
        values(&classification(&mut f, &saved["reference"]), "tags"),
        vec!["frost"]
    );
}

#[test]
fn classify_sets_and_clears_explicit_values_without_a_suggestion() {
    let mut f = Fixture::new();
    let saved = f.save(
        "k",
        "# Note\n\nBody.\n",
        json!({ "date": "2026-12-01", "kind": "memo" }),
    );
    f.ok(
        "classify",
        json!({
            "reference": saved["reference"],
            "set": { "date": "2026-12-12", "kind": "diary", "tags": ["frost"] },
        }),
    );
    let c = classification(&mut f, &saved["reference"]);
    assert_eq!(c["date"]["value"], "2026-12-12");
    assert_eq!(c["date"]["source"], "explicit");
    assert_eq!(c["kind"]["value"], "diary");
    assert_eq!(sources(&c, "tags", "frost"), vec!["explicit"]);
    f.ok(
        "classify",
        json!({ "reference": saved["reference"], "clear": { "date": true, "tags": ["frost"] } }),
    );
    let c = classification(&mut f, &saved["reference"]);
    assert_eq!(c["date"]["value"], "2026-12-01");
    assert_eq!(c["date"]["source"], "writer");
    assert!(values(&c, "tags").is_empty());
}

#[test]
fn explicit_only_filters_ignore_inferred_values() {
    let mut f = Fixture::new();
    let saved = f.save("k", "# Note\n\nBody.\n", json!({ "tags": ["frost"] }));
    let inferred = f.ok("search", json!({ "filters": { "tag": "frost" } }));
    assert_eq!(references(&inferred).len(), 1);
    let explicit = f.ok(
        "search",
        json!({ "filters": { "tag": "frost", "explicit_only": true } }),
    );
    assert!(references(&explicit).is_empty());
    f.ok(
        "decide",
        json!({ "reference": saved["reference"], "facet": "tags", "value": "frost", "verdict": "confirm" }),
    );
    let confirmed = f.ok(
        "search",
        json!({ "filters": { "tag": "frost", "explicit_only": true } }),
    );
    assert_eq!(references(&confirmed).len(), 1);
}

#[test]
fn an_invalid_date_is_malformed() {
    let mut f = Fixture::new();
    let saved = f.save("k", "# Note\n\nBody.\n", json!({}));
    assert_eq!(
        f.error_code(
            "classify",
            json!({ "reference": saved["reference"], "set": { "date": "12/12" } })
        ),
        "malformed_request"
    );
}

#[test]
fn a_decision_applies_to_a_value_written_in_another_case_or_width() {
    let mut f = Fixture::new();
    let saved = f.save("k", "# Guide\n\nBody.\n", json!({}));
    let decide = |f: &mut Fixture, value: &str, verdict: &str| {
        f.ok(
            "decide",
            json!({ "reference": saved["reference"], "facet": "tags", "value": value, "verdict": verdict }),
        );
        let c = classification(f, &saved["reference"]);
        values(&c, "tags")
    };
    assert_eq!(decide(&mut f, "frost", "confirm"), vec!["frost"]);
    assert!(decide(&mut f, "Frost", "reject").is_empty());
    assert_eq!(decide(&mut f, "ＦＲＯＳＴ", "confirm"), vec!["ＦＲＯＳＴ"]);
    assert!(decide(&mut f, "frost", "undo").is_empty());
}

#[test]
fn undoing_a_rejection_written_in_another_case_restores_the_value() {
    let mut f = Fixture::new();
    let saved = f.save("k", "# Guide\n\nBody.\n", json!({ "tags": ["frost"] }));
    for (value, verdict) in [("FROST", "reject"), ("Frost", "undo")] {
        f.ok(
            "decide",
            json!({ "reference": saved["reference"], "facet": "tags", "value": value, "verdict": verdict }),
        );
    }
    let c = classification(&mut f, &saved["reference"]);
    assert_eq!(values(&c, "tags"), vec!["frost"]);
}
