use super::fixture::*;
use serde_json::{Value, json};

struct Evening {
    guide: Value,
    diary: Value,
    signal: Value,
}

fn evening(f: &mut Fixture) -> Evening {
    let guide = f.save(
        "g",
        "# Field guide\n\n## Light\n\nUse a dim red lamp to keep your eyes adjusted to the dark.\n\n## Warmth\n\nWrap the eyepiece.\n",
        json!({ "topics": ["Star Club"], "kind": "guide" }),
    );
    let diary = f.save(
        "d",
        "# First frost\n\nAt Star Club we wrapped the eyepiece in a scarf.\n",
        json!({ "date": "2026-12-12", "kind": "diary" }),
    );
    let signal = f.save(
        "s",
        "# Traffic signal\n\nThe red light at the crossing stayed on.\n",
        json!({ "kind": "memo" }),
    );
    Evening {
        guide,
        diary,
        signal,
    }
}

fn reference(v: &Value) -> String {
    v["reference"].as_str().unwrap().to_string()
}

#[test]
fn a_verbatim_phrase_finds_the_passage_and_its_heading() {
    let mut f = Fixture::new();
    let e = evening(&mut f);
    let found = f.ok("search", json!({ "query": "dim red lamp" }));
    assert_eq!(references(&found), vec![reference(&e.guide)]);
    let passage = &found["results"][0]["passages"][0];
    assert_eq!(passage["heading"], json!(["Field guide", "Light"]));
    assert!(
        passage["excerpt"]
            .as_str()
            .unwrap()
            .contains("dim red lamp")
    );
    assert_eq!(found["results"][0]["reasons"][0]["source"], "text");
}

#[test]
fn a_query_inside_a_word_matches() {
    let mut f = Fixture::new();
    let e = evening(&mut f);
    let found = f.ok("search", json!({ "query": "yepie" }));
    assert_eq!(found["results"].as_array().unwrap().len(), 2);
    assert!(references(&found).contains(&reference(&e.diary)));
}

#[test]
fn japanese_text_matches_verbatim_ignoring_width() {
    let mut f = Fixture::new();
    let saved = f.save(
        "j",
        "# 観測会\n\n暗順応を保つため、赤いライトを使う。ＡＢＣ班は先に着く。\n",
        json!({}),
    );
    for query in ["赤いライト", "暗", "ABC班"] {
        let found = f.ok("search", json!({ "query": query }));
        assert_eq!(references(&found), vec![reference(&saved)], "{query}");
    }
}

#[test]
fn a_question_finds_documents_sharing_its_words() {
    let mut f = Fixture::new();
    let e = evening(&mut f);
    let found = f.ok(
        "search",
        json!({ "query": "how should I keep my eyes adjusted?" }),
    );
    assert_eq!(references(&found)[0], reference(&e.guide));
}

#[test]
fn filters_restrict_results_by_kind_topic_date_and_folder() {
    let mut f = Fixture::new();
    let e = evening(&mut f);
    let diaries = f.ok(
        "search",
        json!({ "query": "eyepiece", "filters": { "kind": "diary" } }),
    );
    assert_eq!(references(&diaries), vec![reference(&e.diary)]);
    let club = f.ok(
        "search",
        json!({ "query": "red", "filters": { "topic": "Star Club" } }),
    );
    assert_eq!(references(&club), vec![reference(&e.guide)]);
    let explicit = f.ok(
        "search",
        json!({ "query": "eyepiece", "filters": { "topic": "Star Club", "explicit_only": true } }),
    );
    assert!(references(&explicit).is_empty());
    let dated = f.ok(
        "search",
        json!({ "filters": { "date_from": "2026-12-01", "date_to": "2026-12-31" } }),
    );
    assert_eq!(references(&dated), vec![reference(&e.diary)]);
    let folder = f.ok("search", json!({ "filters": { "folder": "Topics" } }));
    assert_eq!(references(&folder), vec![reference(&e.guide)]);
}

#[test]
fn a_selective_filter_does_not_hide_matching_documents_behind_the_limit() {
    let mut f = Fixture::new();
    for i in 0..30 {
        f.save(
            &format!("n{i}"),
            &format!("# Note {i}\n\nThe eyepiece fogged.\n"),
            json!({}),
        );
    }
    let e = evening(&mut f);
    let found = f.ok(
        "search",
        json!({ "query": "eyepiece", "limit": 3, "filters": { "kind": "diary" } }),
    );
    assert_eq!(references(&found), vec![reference(&e.diary)]);
}

#[test]
fn a_restricted_semantic_lookup_reports_unavailability() {
    let mut f = Fixture::new();
    evening(&mut f);
    assert_eq!(
        f.error_code(
            "search",
            json!({ "query": "night vision", "mode": "semantic" })
        ),
        "semantic_unavailable"
    );
}

#[test]
fn a_normal_lookup_reports_which_sources_contributed() {
    let mut f = Fixture::new();
    evening(&mut f);
    let found = f.ok("search", json!({ "query": "zzzz" }));
    assert!(found["results"].as_array().unwrap().is_empty());
    assert_eq!(found["sources"]["text"], "available");
    assert_eq!(found["sources"]["semantic"], "unavailable");
    assert!(found["last_scan"].is_string());
}

#[test]
fn results_are_limited_and_can_be_continued() {
    let mut f = Fixture::new();
    for i in 0..5 {
        f.save(
            &format!("n{i}"),
            &format!("# Note {i}\n\nThe eyepiece fogged.\n"),
            json!({}),
        );
    }
    let first = f.ok("search", json!({ "query": "eyepiece", "limit": 2 }));
    assert_eq!(first["results"].as_array().unwrap().len(), 2);
    assert_eq!(first["more"], true);
    let rest = f.ok(
        "search",
        json!({ "query": "eyepiece", "limit": 10, "cursor": first["cursor"] }),
    );
    assert_eq!(rest["results"].as_array().unwrap().len(), 3);
    assert_eq!(rest["more"], false);
    let mut all = references(&first);
    all.extend(references(&rest));
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 5);
}

#[test]
fn a_result_whose_file_changed_since_indexing_is_marked_changed() {
    let mut f = Fixture::new();
    let e = evening(&mut f);
    let path = e.guide["path"].as_str().unwrap();
    let text = std::fs::read_to_string(path).unwrap();
    std::fs::write(path, text.replace("Wrap", "Cover")).unwrap();
    let found = f.ok("search", json!({ "query": "dim red lamp" }));
    assert_eq!(found["results"][0]["changed"], true);
}

#[test]
fn similar_finds_documents_with_shared_wording_and_excludes_the_source() {
    let mut f = Fixture::new();
    let e = evening(&mut f);
    let red = f.save(
        "r",
        "# Red light\n\nA dim red lamp glowed near the dark field.\n",
        json!({}),
    );
    let found = f.ok("similar", json!({ "reference": red["reference"] }));
    let refs = references(&found);
    assert_eq!(refs[0], reference(&e.guide));
    assert!(!refs.contains(&reference(&red)));
    assert_eq!(found["results"][0]["reasons"][0]["source"], "text");
}

#[test]
fn a_rejected_pair_is_marked_in_similar_from_either_side() {
    let mut f = Fixture::new();
    let e = evening(&mut f);
    let red = f.save(
        "r",
        "# Red light\n\nA dim red lamp glowed near the dark field.\n",
        json!({}),
    );
    f.ok(
        "decide",
        json!({ "pair": [red["reference"], e.guide["reference"]], "verdict": "reject" }),
    );
    let from_red = f.ok("similar", json!({ "reference": red["reference"] }));
    let guide_hit = from_red["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["reference"] == e.guide["reference"])
        .unwrap();
    assert_eq!(guide_hit["rejected"], true);
    let from_guide = f.ok("similar", json!({ "reference": e.guide["reference"] }));
    let red_hit = from_guide["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["reference"] == red["reference"])
        .unwrap();
    assert_eq!(red_hit["rejected"], true);
}

#[test]
fn related_shows_links_backlinks_and_unresolved_links() {
    let mut f = Fixture::new();
    let e = evening(&mut f);
    let index = f.save(
        "i",
        "# Index\n\nSee [the guide](../Topics/Star%20Club/Field%20guide.md) and [missing](../Nowhere.md).\n",
        json!({ "destination": "Lists/Index.md" }),
    );
    let related = f.ok("related", json!({ "reference": index["reference"] }));
    assert_eq!(related["links"][0]["reference"], e.guide["reference"]);
    assert_eq!(related["unresolved"], json!(["../Nowhere.md"]));
    let back = f.ok("related", json!({ "reference": e.guide["reference"] }));
    assert_eq!(back["backlinks"][0]["reference"], index["reference"]);
}

#[test]
fn related_shows_documents_sharing_a_topic_and_leaves_out_rejected_suggestions() {
    let mut f = Fixture::new();
    let e = evening(&mut f);
    let other = f.save(
        "o",
        "# Club rules\n\nArrive early.\n",
        json!({ "topics": ["Star Club"] }),
    );
    let related = f.ok("related", json!({ "reference": e.guide["reference"] }));
    let shared = related["shared"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["reference"] == other["reference"])
        .unwrap();
    assert_eq!(shared["topics"], json!(["Star Club"]));
    f.ok(
        "suggest",
        json!({ "reference": e.guide["reference"], "related": [e.signal["reference"]] }),
    );
    let suggested = f.ok("related", json!({ "reference": e.guide["reference"] }));
    assert_eq!(
        suggested["suggested"][0]["reference"],
        e.signal["reference"]
    );
    f.ok(
        "decide",
        json!({ "pair": [e.signal["reference"], e.guide["reference"]], "verdict": "reject" }),
    );
    let after = f.ok("related", json!({ "reference": e.guide["reference"] }));
    assert!(after["suggested"].as_array().unwrap().is_empty());
}

#[test]
fn looking_up_candidates_never_changes_editorial_state() {
    let mut f = Fixture::new();
    let e = evening(&mut f);
    let before = f.ok("read", json!({ "reference": e.guide["reference"] }));
    f.ok("search", json!({ "query": "lamp" }));
    f.ok("similar", json!({ "reference": e.guide["reference"] }));
    f.ok("related", json!({ "reference": e.guide["reference"] }));
    let after = f.ok("read", json!({ "reference": e.guide["reference"] }));
    assert_eq!(before["classification"], after["classification"]);
}

#[test]
fn a_link_to_a_copy_awaiting_review_is_listed_as_unresolved() {
    let mut f = Fixture::new();
    let saved = f.save("n", "# Note\n\nBody.\n", json!({}));
    std::fs::copy(
        saved["path"].as_str().unwrap(),
        f.root().join("Inbox/Copy.md"),
    )
    .unwrap();
    f.ok("refresh", json!({}));
    let index = f.save(
        "i",
        "# Index\n\n[copy](Copy.md)\n",
        json!({ "destination": "Inbox/Index.md" }),
    );
    assert_eq!(index["unresolved_links"], json!(["Copy.md"]));
    let related = f.ok("related", json!({ "reference": index["reference"] }));
    assert_eq!(related["unresolved"], json!(["Copy.md"]));
}

#[test]
fn a_double_bracket_link_finds_a_document_by_its_file_name_wherever_it_is() {
    let mut f = Fixture::new();
    let guide = f.save(
        "g",
        "# Field guide\n\nLamps.\n",
        json!({ "destination": "Guides/" }),
    );
    let diary = f.save(
        "d",
        "# Diary\n\nSee [[Field guide]], [[field GUIDE#Lamps|the lamps]] and ![[Guides/Field guide]].\n",
        json!({}),
    );
    assert_eq!(diary["unresolved_links"], json!([]));
    let related = f.ok("related", json!({ "reference": diary["reference"] }));
    assert_eq!(related["links"].as_array().unwrap().len(), 1);
    assert_eq!(related["links"][0]["reference"], guide["reference"]);
    let back = f.ok("related", json!({ "reference": guide["reference"] }));
    assert_eq!(back["backlinks"][0]["reference"], diary["reference"]);
}

#[test]
fn a_double_bracket_link_survives_a_move_of_its_target() {
    let mut f = Fixture::new();
    let guide = f.save("g", "# 観測の手引き\n\nLamps.\n", json!({}));
    let diary = f.save("d", "# Diary\n\nSee [[観測の手引き]].\n", json!({}));
    f.ok(
        "move",
        json!({ "reference": guide["reference"], "destination": "Guides/", "version": guide["version"] }),
    );
    let related = f.ok("related", json!({ "reference": diary["reference"] }));
    assert_eq!(
        related["links"][0]["relative_path"],
        "Guides/観測の手引き.md"
    );
}

#[test]
fn a_double_bracket_link_resolves_once_its_target_is_written() {
    let mut f = Fixture::new();
    let diary = f.save("d", "# Diary\n\nSee [[Later]].\n", json!({}));
    assert_eq!(diary["unresolved_links"], json!(["[[Later]]"]));
    let later = f.save("l", "# Later\n\nHere.\n", json!({}));
    let related = f.ok("related", json!({ "reference": diary["reference"] }));
    assert_eq!(related["links"][0]["reference"], later["reference"]);
    assert_eq!(related["unresolved"], json!([]));
}

#[test]
fn a_double_bracket_link_that_fits_two_documents_stays_unresolved() {
    let mut f = Fixture::new();
    let one = f.save("1", "# Plan\n\nOne.\n", json!({ "destination": "A/" }));
    f.save("2", "# Plan\n\nTwo.\n", json!({ "destination": "B/" }));
    let diary = f.save("d", "# Diary\n\n[[Plan]] and [[A/Plan]].\n", json!({}));
    assert_eq!(diary["unresolved_links"], json!(["[[Plan]]"]));
    let related = f.ok("related", json!({ "reference": diary["reference"] }));
    assert_eq!(related["links"].as_array().unwrap().len(), 1);
    assert_eq!(related["links"][0]["reference"], one["reference"]);
    let two = f.ok("related", json!({ "path": "B/Plan.md" }));
    assert_eq!(two["backlinks"], json!([]));
}

#[test]
fn a_document_is_no_backlink_target_of_a_path_that_fits_another_as_well() {
    let mut f = Fixture::new();
    std::fs::create_dir_all(f.root().join("Guides")).unwrap();
    for name in ["A", "\u{ff21}"] {
        std::fs::write(f.root().join(format!("Guides/{name}.md")), "# Guide\n").unwrap();
    }
    f.ok("refresh", json!({}));
    let diary = f.save("d", "# Diary\n\n[[Guides/A]].\n", json!({}));
    assert_eq!(diary["unresolved_links"], json!(["[[Guides/A]]"]));
    let one = f.ok("related", json!({ "path": "Guides/A.md" }));
    assert_eq!(one["backlinks"], json!([]));
}

#[test]
fn double_brackets_inside_code_are_not_links() {
    let mut f = Fixture::new();
    for (key, text) in [
        ("c", "Use `[[bin]]`.\n\n```toml\n[[example]]\n```\n"),
        ("n", "````markdown\n```\n[[a]]\n```\n[[b]]\n````\n"),
        ("i", "```\n```toml\n[[a]]\n```\n"),
        ("t", "~~~\n```\n[[a]]\n~~~\n"),
    ] {
        let saved = f.save(key, &format!("# Config\n\n{text}"), json!({}));
        assert_eq!(saved["unresolved_links"], json!([]), "{text}");
    }
    let after = f.save("o", "# Use\n\n````\n```\n````\n[[after]]\n", json!({}));
    assert_eq!(after["unresolved_links"], json!(["[[after]]"]));
}

#[test]
fn an_index_from_an_earlier_build_is_rebuilt() {
    let mut f = Fixture::new();
    f.save("g", "# Guide\n\nLamps.\n", json!({}));
    let diary = f.save("d", "# Diary\n\nSee [[Guide]].\n", json!({}));
    let index = f.index();
    rusqlite::Connection::open(index)
        .unwrap()
        .execute_batch("DELETE FROM links; PRAGMA user_version = 0;")
        .unwrap();
    f.reopen();
    let related = f.ok("related", json!({ "reference": diary["reference"] }));
    assert_eq!(related["links"].as_array().unwrap().len(), 1);
}

fn wording(found: &Value) -> Vec<&str> {
    found["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["reasons"][0]["match"].as_str().unwrap())
        .collect()
}

#[test]
fn a_result_says_how_much_of_the_query_its_text_holds() {
    let mut f = Fixture::new();
    evening(&mut f);
    for (query, expected) in [
        ("dim red lamp", "phrase"),
        ("lamp adjusted dim", "words"),
        ("lamp for the kitchen", "some_words"),
    ] {
        let found = f.ok("search", json!({ "query": query }));
        assert_eq!(wording(&found)[0], expected, "{query}");
    }
}

#[test]
fn a_search_without_the_model_that_answers_nothing_says_what_was_not_tried() {
    let mut f = Fixture::new();
    evening(&mut f);
    for query in ["preserving night vision", "lamp for the kitchen"] {
        let found = f.ok("search", json!({ "query": query }));
        assert!(found["hint"].is_string(), "{query}: {found}");
    }
}

#[test]
fn a_search_that_was_answered_or_wanted_text_alone_carries_no_hint() {
    let mut f = Fixture::new();
    evening(&mut f);
    for request in [
        json!({ "query": "dim red lamp" }),
        json!({ "query": "dim red lamp", "cursor": "10" }),
        json!({ "query": "preserving night vision", "mode": "text" }),
        json!({ "filters": { "topic": "Unknown" } }),
    ] {
        let found = f.ok("search", request.clone());
        assert!(found.get("hint").is_none(), "{request}: {found}");
    }
}
