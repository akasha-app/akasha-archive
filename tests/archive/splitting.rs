use super::fixture::*;
use serde_json::{Value, json};

const BOTH: &str = "# Equipment\n\nUse a red lamp.\n\nCarry two batteries.\n";

fn equipment(f: &mut Fixture) -> Value {
    f.save(
        "e",
        BOTH,
        json!({ "destination": "Guides/Equipment.md", "topics": ["Star Club"], "tags": ["kit"] }),
    )
}

fn split(original: &Value) -> Value {
    json!({
        "key": "split",
        "reference": original["reference"],
        "version": original["version"],
        "passage": { "old": "\nCarry two batteries.\n", "new": "" },
        "parts": [{ "text": "# Batteries\n\nCarry two batteries.\n" }],
    })
}

fn documents(f: &mut Fixture) -> usize {
    f.ok("search", json!({}))["results"]
        .as_array()
        .unwrap()
        .len()
}

#[test]
fn a_split_saves_each_part_beside_the_original_and_shortens_it() {
    let mut f = Fixture::new();
    let original = equipment(&mut f);
    let done = f.ok("split", split(&original));
    assert_eq!(done["outcome"], "applied");
    assert_eq!(done["reference"], original["reference"]);
    let part = &done["parts"][0];
    assert_ne!(part["reference"], original["reference"]);
    assert_eq!(part["relative_path"], "Guides/Batteries.md");
    assert!(
        f.read_file(part)
            .ends_with("# Batteries\n\nCarry two batteries.\n")
    );
    let read = f.ok("read", json!({ "reference": original["reference"] }));
    assert_eq!(read["version"], done["version"]);
    assert!(
        read["text"]
            .as_str()
            .unwrap()
            .ends_with("# Equipment\n\nUse a red lamp.\n")
    );
}

#[test]
fn a_part_carries_the_topics_and_tags_of_the_original_and_its_own_hints() {
    let mut f = Fixture::new();
    let original = equipment(&mut f);
    let mut request = split(&original);
    request["parts"][0]["tags"] = json!(["power"]);
    request["parts"][0]["destination"] = json!("Elsewhere/");
    let done = f.ok("split", request);
    let part = f.ok(
        "read",
        json!({ "reference": done["parts"][0]["reference"] }),
    );
    assert_eq!(part["relative_path"], "Elsewhere/Batteries.md");
    let values = |facet: &str| -> Vec<&str> {
        let mut found: Vec<&str> = part["classification"][facet]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["value"].as_str().unwrap())
            .collect();
        found.sort_unstable();
        found
    };
    assert_eq!(values("topics"), ["Star Club"]);
    assert_eq!(values("tags"), ["kit", "power"]);
    let related = f.ok("related", json!({ "reference": part["reference"] }));
    assert_eq!(related["suggested"][0]["reference"], original["reference"]);
}

#[test]
fn a_split_of_a_changed_document_is_stale_and_saves_no_part() {
    let mut f = Fixture::new();
    let original = equipment(&mut f);
    let path = original["path"].as_str().unwrap().to_string();
    let edited = f.read_file(&original) + "More.\n";
    std::fs::write(&path, &edited).unwrap();
    let response = f.ok("split", split(&original));
    assert_eq!(response["outcome"], "stale");
    assert_eq!(response["parts"], json!([]));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);
    assert_eq!(documents(&mut f), 1);
}

#[test]
fn a_split_that_cannot_be_carried_out_saves_no_part() {
    let mut f = Fixture::new();
    let original = equipment(&mut f);
    let before = f.read_file(&original);
    let good = json!({ "text": "# Good\n\nBody.\n" });
    let mut cases = Vec::new();
    let mut missing = split(&original);
    missing["passage"]["old"] = json!("never written");
    cases.push((missing, "passage_missing"));
    let mut outside = split(&original);
    outside["parts"] = json!([good, { "text": "# Bad\n", "destination": "../Bad.md" }]);
    cases.push((outside, "invalid_destination"));
    let mut empty = split(&original);
    empty["parts"] = json!([]);
    cases.push((empty, "malformed_request"));
    let mut keyless = split(&original);
    keyless.as_object_mut().unwrap().remove("key");
    cases.push((keyless, "malformed_request"));
    for (request, code) in cases {
        assert_eq!(f.error_code("split", request.clone()), code, "{request}");
        assert_eq!(documents(&mut f), 1, "{request}");
        assert_eq!(f.read_file(&original), before);
    }
}

#[test]
fn repeating_a_split_with_its_key_saves_no_second_part() {
    let mut f = Fixture::new();
    let original = equipment(&mut f);
    let first = f.ok("split", split(&original));
    let again = f.ok("split", split(&original));
    assert_eq!(again["repeat"], true);
    assert_eq!(
        again["parts"][0]["reference"],
        first["parts"][0]["reference"]
    );
    assert_eq!(documents(&mut f), 2);
}

fn forget_the_answer(f: &Fixture) {
    let states = f.dir.path().join("data/archive-state");
    let state = std::fs::read_dir(states)
        .unwrap()
        .flatten()
        .flat_map(|dir| std::fs::read_dir(dir.path()).unwrap().flatten())
        .map(|file| file.path())
        .find(|path| path.extension().is_some_and(|ext| ext == "sqlite3"))
        .unwrap();
    let forgotten = rusqlite::Connection::open(state)
        .unwrap()
        .execute("DELETE FROM receipts WHERE key = 'split'", [])
        .unwrap();
    assert_eq!(forgotten, 1);
}

#[test]
fn repeating_a_split_interrupted_before_its_answer_finishes_it_once() {
    let mut f = Fixture::new();
    let original = equipment(&mut f);
    let first = f.ok("split", split(&original));
    forget_the_answer(&f);
    let again = f.ok("split", split(&original));
    assert_eq!(again["outcome"], "applied");
    assert_eq!(
        again["parts"][0]["reference"],
        first["parts"][0]["reference"]
    );
    assert_eq!(documents(&mut f), 2);
}

#[test]
fn an_interrupted_split_resumes_even_if_shortening_changed_what_rules_infer() {
    let mut f = Fixture::new();
    std::fs::write(
        f.root().join(".akasha/rules.json"),
        r#"{ "tags": [{ "tag": "power", "text_contains": "batteries" }] }"#,
    )
    .unwrap();
    f.reopen();
    let original = equipment(&mut f);
    let first = f.ok("split", split(&original));
    forget_the_answer(&f);
    let again = f.ok("split", split(&original));
    assert_eq!(
        again["parts"][0]["reference"],
        first["parts"][0]["reference"]
    );
    assert_eq!(documents(&mut f), 2);
}

#[test]
fn a_split_leaves_the_answers_to_other_keys_alone() {
    let mut f = Fixture::new();
    let original = equipment(&mut f);
    let other = json!({ "key": "split:split:parts", "text": "# Other\n" });
    let saved = f.ok("save", other.clone());
    f.ok("split", split(&original));
    let again = f.ok("save", other);
    assert_eq!(again["reference"], saved["reference"]);
    assert_eq!(
        f.error_code("save", json!({ "key": "\u{1f}own", "text": "# Own\n" })),
        "malformed_request"
    );
}

#[test]
fn an_interrupted_split_saves_nothing_more_once_the_original_changed() {
    let mut f = Fixture::new();
    let original = equipment(&mut f);
    let mut request = split(&original);
    request["parts"] = json!([
        { "text": "# First\n\nBody.\n" },
        { "text": "# Second\n\nBody.\n", "destination": "Blocked/Second.md" },
    ]);
    let obstacle = f.root().join("Blocked");
    std::fs::write(&obstacle, "a file where a folder should be").unwrap();
    f.error_code("split", request.clone());
    std::fs::remove_file(&obstacle).unwrap();
    let path = original["path"].as_str().unwrap().to_string();
    std::fs::write(&path, f.read_file(&original) + "More.\n").unwrap();
    let response = f.ok("split", request);
    assert_eq!(response["outcome"], "stale");
    assert_eq!(response["parts"].as_array().unwrap().len(), 1);
    assert_eq!(response["parts"][0]["relative_path"], "Guides/First.md");
    assert!(!obstacle.exists());
}
