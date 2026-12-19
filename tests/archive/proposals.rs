use super::fixture::*;
use serde_json::{Value, json};

fn moves(f: &mut Fixture) -> Vec<(String, String)> {
    f.ok("propose", json!({}))["moves"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m["relative_path"].as_str().unwrap().to_string(),
                m["destination"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn moved(from: &str, to: &str) -> Vec<(String, String)> {
    vec![(from.to_string(), to.to_string())]
}

fn relocate(f: &mut Fixture, document: &Value, destination: &str) {
    let preview = f.ok(
        "move",
        json!({ "reference": document["reference"], "destination": destination }),
    );
    let done = f.ok(
        "move",
        json!({
            "reference": document["reference"],
            "destination": destination,
            "version": preview["version"],
        }),
    );
    assert_eq!(done["moved"], true);
}

fn write(f: &Fixture, path: &str, text: &str) {
    let path = f.root().join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn on_disk(f: &Fixture, path: &str) -> String {
    std::fs::read_to_string(f.root().join(path)).unwrap()
}

#[test]
fn a_note_in_the_inbox_is_offered_the_folder_of_the_topic_it_gained() {
    let mut f = Fixture::new();
    f.save(
        "g",
        "# Guide\n\nText.\n",
        json!({ "topics": ["Star Club"] }),
    );
    let light = f.save("l", "# Red light\n\nIt blinked.\n", json!({}));
    let index = f.save(
        "i",
        "# Index\n\n[light](../Inbox/Red%20light.md)\n",
        json!({ "destination": "Lists/Index.md" }),
    );
    assert_eq!(moves(&mut f), vec![]);
    let path = light["path"].as_str().unwrap();
    std::fs::write(path, f.read_file(&light) + "\nSeen at Star Club.\n").unwrap();

    let proposed = f.ok("propose", json!({}));
    let offer = &proposed["moves"][0];
    assert_eq!(offer["reference"], light["reference"]);
    assert_eq!(offer["destination"], "Topics/Star Club/Red light.md");
    assert_eq!(
        offer["reason"],
        json!({ "facet": "topics", "value": "Star Club", "sources": ["rule"] })
    );
    assert_eq!(offer["affected_links"][0]["reference"], index["reference"]);
    assert!(f.root().join("Inbox/Red light.md").exists());

    f.ok(
        "move",
        json!({
            "reference": offer["reference"],
            "destination": offer["destination"],
            "version": offer["version"],
        }),
    );
    assert!(f.root().join("Topics/Star Club/Red light.md").exists());
    assert_eq!(moves(&mut f), vec![]);
}

#[test]
fn a_document_that_became_a_diary_entry_is_offered_its_month() {
    let mut f = Fixture::new();
    let saved = f.save("d", "# First frost\n\nText.\n", json!({}));
    f.ok(
        "classify",
        json!({ "reference": saved["reference"], "set": { "date": "2026-12-12", "kind": "diary" } }),
    );
    assert_eq!(
        moves(&mut f),
        moved(
            "Inbox/First frost.md",
            "Diary/2026/12/2026-12-12 First frost.md"
        )
    );
}

#[test]
fn a_document_is_offered_another_topic_only_when_its_folder_no_longer_fits() {
    let mut f = Fixture::new();
    let saved = f.save("a", "# Note\n\nText.\n", json!({ "topics": ["Lamps"] }));
    let reference = saved["reference"].clone();
    f.ok(
        "classify",
        json!({ "reference": reference, "set": { "topics": ["Winter"] } }),
    );
    assert_eq!(moves(&mut f), vec![]);
    f.ok(
        "decide",
        json!({ "reference": reference, "facet": "topics", "value": "Lamps", "verdict": "reject" }),
    );
    assert_eq!(
        moves(&mut f),
        moved("Topics/Lamps/Note.md", "Topics/Winter/Note.md")
    );
}

#[test]
fn several_topics_give_no_single_home() {
    let mut f = Fixture::new();
    f.save(
        "a",
        "# Note\n\nText.\n",
        json!({ "topics": ["Lamps", "Winter"] }),
    );
    assert_eq!(moves(&mut f), vec![]);
}

#[test]
fn a_document_in_a_folder_the_reader_chose_stays_there() {
    let mut f = Fixture::new();
    for (key, destination) in [
        ("a", "Letters/"),
        ("b", "Topics/Lamps/Repairs/"),
        ("c", "Inbox/Later/"),
    ] {
        f.save(
            key,
            "# Note\n\nText.\n",
            json!({ "destination": destination, "topics": ["Winter"] }),
        );
    }
    assert_eq!(moves(&mut f), vec![]);
}

#[test]
fn a_rejected_home_is_not_offered_again_until_the_rejection_is_undone() {
    let mut f = Fixture::new();
    let saved = f.save(
        "a",
        "# Note\n\nText.\n",
        json!({ "topics": ["Winter"], "destination": "Inbox/" }),
    );
    let offered = moved("Inbox/Note.md", "Topics/Winter/Note.md");
    assert_eq!(moves(&mut f), offered);
    let decision = |verdict: &str| json!({ "reference": saved["reference"], "destination": "Topics/Winter/Note.md", "verdict": verdict });
    f.ok("decide", decision("reject"));
    assert_eq!(moves(&mut f), vec![]);
    let mut f = f.lose_index();
    assert_eq!(moves(&mut f), vec![]);
    f.ok("decide", decision("undo"));
    assert_eq!(moves(&mut f), offered);
    assert_eq!(
        f.error_code("decide", decision("confirm")),
        "malformed_request"
    );
}

#[test]
fn an_offered_destination_never_names_a_file_that_is_there() {
    let mut f = Fixture::new();
    f.save("a", "# Note\n\nOne.\n", json!({ "topics": ["Winter"] }));
    f.save(
        "b",
        "# Note\n\nTwo.\n",
        json!({ "topics": ["Winter"], "destination": "Inbox/" }),
    );
    let offered = moves(&mut f);
    assert_eq!(offered.len(), 1);
    assert!(!f.root().join(&offered[0].1).exists());
    assert!(offered[0].1.starts_with("Topics/Winter/Note"));
}

#[test]
fn a_limit_shortens_the_offers_and_says_so() {
    let mut f = Fixture::new();
    for key in ["a", "b", "c"] {
        f.save(
            key,
            "# Note\n\nText.\n",
            json!({ "topics": ["Winter"], "destination": "Inbox/" }),
        );
    }
    let some = f.ok("propose", json!({ "limit": 2 }));
    assert_eq!(some["moves"].as_array().unwrap().len(), 2);
    assert_eq!(some["more"], true);
    let all = f.ok("propose", json!({ "limit": 3 }));
    assert_eq!(all["moves"].as_array().unwrap().len(), 3);
    assert_eq!(all["more"], false);
}

#[test]
fn links_to_a_moved_document_are_repaired_on_request() {
    let mut f = Fixture::new();
    let guide = f.save("g", "# Guide\n\nText.\n", json!({ "destination": "A/" }));
    let text = "---\r\n# kept\r\ntags:   [x]\r\nsee: \"[g](../A/Guide.md)\"\r\n---\r\n# Index\r\n\r\n\
        ![the guide](../A/Guide.md#lamp \"Title\"), <../A/Guide.md> and `[x](../A/Guide.md)`.\r\n\r\n    [x](../A/Guide.md)\r\n";
    write(&f, "Lists/Index.md", text);
    f.ok("refresh", json!({}));
    relocate(&mut f, &guide, "B c/Field (guide).md");

    let proposed = f.ok("propose", json!({}));
    let offer = &proposed["repairs"][0];
    assert_eq!(offer["relative_path"], "Lists/Index.md");
    assert_eq!(
        offer["links"],
        json!([{
            "link": "../A/Guide.md",
            "replacement": "../B%20c/Field%20%28guide%29.md",
            "target": "B c/Field (guide).md",
        }])
    );
    assert_eq!(on_disk(&f, "Lists/Index.md"), text);

    let request = json!({ "reference": offer["reference"], "version": offer["version"] });
    let repaired = f.ok("repair", request.clone());
    assert_eq!(repaired["repaired"], true);
    assert_eq!(repaired["outcome"], "applied");
    assert_eq!(
        on_disk(&f, "Lists/Index.md"),
        text.replace(
            "guide](../A/Guide.md",
            "guide](../B%20c/Field%20%28guide%29.md"
        )
    );
    assert_eq!(f.ok("propose", json!({}))["repairs"], json!([]));
    assert_eq!(f.ok("repair", request)["outcome"], "stale");
    let related = f.ok("related", json!({ "reference": guide["reference"] }));
    assert_eq!(related["backlinks"][0]["relative_path"], "Lists/Index.md");
}

#[test]
fn links_of_a_moved_document_are_repaired_from_its_new_place() {
    let mut f = Fixture::new();
    f.save("g", "# Guide\n\nText.\n", json!({ "destination": "A/" }));
    write(&f, "A/chart.png", "image");
    let note = f.save(
        "n",
        "# Note\n\n[guide](Guide.md) ![chart](chart.png) [gone](Gone.md)\n",
        json!({ "destination": "A/" }),
    );
    relocate(&mut f, &note, "B/C/");
    let preview = f.ok("repair", json!({ "reference": note["reference"] }));
    assert_eq!(preview["repaired"], false);
    let done = f.ok(
        "repair",
        json!({ "reference": note["reference"], "version": preview["version"] }),
    );
    assert_eq!(done["unresolved_links"], json!(["Gone.md"]));
    assert!(
        on_disk(&f, "B/C/Note.md")
            .ends_with("[guide](../../A/Guide.md) ![chart](../../A/chart.png) [gone](Gone.md)\n")
    );
}

#[test]
fn links_by_name_follow_a_renamed_document() {
    let mut f = Fixture::new();
    let guide = f.save("g", "# Guide\n\nText.\n", json!({ "destination": "A/" }));
    let note = f.save(
        "n",
        "# Note\n\n[[Guide]], [[A/Guide|the guide]] and [[guide#Lamp]].\n",
        json!({}),
    );
    relocate(&mut f, &guide, "A/Field guide.md");
    f.ok(
        "repair",
        json!({ "reference": note["reference"], "version": note["version"] }),
    );
    assert!(
        on_disk(&f, "Inbox/Note.md")
            .ends_with("[[Field guide]], [[Field guide|the guide]] and [[Field guide#Lamp]].\n")
    );
}

#[test]
fn a_link_to_a_merged_document_is_offered_the_one_that_holds_its_text() {
    let mut f = Fixture::new();
    let a = f.save("a", "# One\n\nText.\n", json!({}));
    let b = f.save("b", "# Two\n\nText.\n", json!({}));
    let note = f.save("n", "# Note\n\n[two](Two.md)\n", json!({}));
    f.ok(
        "merge",
        json!({
            "reference": a["reference"],
            "version": a["version"],
            "sources": [{ "reference": b["reference"], "version": b["version"] }],
        }),
    );
    let preview = f.ok("repair", json!({ "reference": note["reference"] }));
    assert_eq!(preview["links"][0]["replacement"], "One.md");
}

#[test]
fn a_move_made_outside_the_command_is_noticed_too() {
    let mut f = Fixture::new();
    f.save("g", "# Guide\n\nText.\n", json!({}));
    let note = f.save("n", "# Note\n\n[guide](Guide.md)\n", json!({}));
    std::fs::create_dir(f.root().join("B")).unwrap();
    std::fs::rename(f.root().join("Inbox/Guide.md"), f.root().join("B/Guide.md")).unwrap();
    f.ok("refresh", json!({}));
    let preview = f.ok("repair", json!({ "reference": note["reference"] }));
    assert_eq!(preview["links"][0]["replacement"], "../B/Guide.md");
}

#[test]
fn a_link_that_could_mean_several_documents_is_not_guessed() {
    let mut f = Fixture::new();
    let note = f.save("n", "# Note\n\n[guide](Guide.md) [[Guide]]\n", json!({}));
    for destination in ["B/", "C/"] {
        let guide = f.save(destination, "# Guide\n\nText.\n", json!({}));
        assert_eq!(guide["relative_path"], "Inbox/Guide.md");
        relocate(&mut f, &guide, &format!("{destination}Renamed.md"));
    }
    let preview = f.ok("repair", json!({ "reference": note["reference"] }));
    assert_eq!(preview["links"], json!([]));
}

#[test]
fn a_rejected_repair_is_not_offered_again_and_others_stay() {
    let mut f = Fixture::new();
    let a = f.save("a", "# One\n\nText.\n", json!({}));
    let b = f.save("b", "# Two\n\nText.\n", json!({}));
    let note = f.save("n", "# Note\n\n[one](One.md) [two](Two.md)\n", json!({}));
    relocate(&mut f, &a, "B/");
    relocate(&mut f, &b, "B/");
    f.ok(
        "decide",
        json!({ "reference": note["reference"], "link": "One.md", "verdict": "reject" }),
    );
    let offered = f.ok("propose", json!({}));
    assert_eq!(offered["repairs"][0]["links"].as_array().unwrap().len(), 1);
    assert_eq!(offered["repairs"][0]["links"][0]["link"], "Two.md");
    f.ok(
        "repair",
        json!({ "reference": note["reference"], "version": note["version"] }),
    );
    assert!(on_disk(&f, "Inbox/Note.md").ends_with("[one](One.md) [two](../B/Two.md)\n"));
    assert_eq!(f.ok("propose", json!({}))["repairs"], json!([]));
}

#[test]
fn a_repair_can_be_limited_to_the_links_it_names() {
    let mut f = Fixture::new();
    let a = f.save("a", "# One\n\nText.\n", json!({}));
    let b = f.save("b", "# Two\n\nText.\n", json!({}));
    let note = f.save("n", "# Note\n\n[one](One.md) [two](Two.md)\n", json!({}));
    relocate(&mut f, &a, "B/");
    relocate(&mut f, &b, "B/");
    let request = |link: &str| json!({ "reference": note["reference"], "version": note["version"], "links": [link] });
    assert_eq!(
        f.error_code("repair", request("Other.md")),
        "malformed_request"
    );
    f.ok("repair", request("One.md"));
    assert!(on_disk(&f, "Inbox/Note.md").ends_with("[one](../B/One.md) [two](Two.md)\n"));
}

#[test]
fn a_repair_keeps_the_text_it_replaced() {
    let mut f = Fixture::new();
    let a = f.save("a", "# One\n\nText.\n", json!({}));
    let note = f.save("n", "# Note\n\n[one](One.md)\n", json!({}));
    relocate(&mut f, &a, "B/");
    let before = f.read_file(&note);
    f.ok(
        "repair",
        json!({ "reference": note["reference"], "version": note["version"] }),
    );
    let read = f.ok("read", json!({ "reference": note["reference"] }));
    assert_eq!(read["replaced"], before);
}
