use super::fixture::*;
use serde_json::{Value, json};

fn club(f: &mut Fixture) -> (Value, Value) {
    let guide = f.save(
        "g",
        "# Field guide\n\nUse a dim red lamp.\n",
        json!({ "topics": ["Star Club"], "tags": ["night sky"] }),
    );
    let diary = f.save(
        "d",
        "# First frost\n\nAt Star Club we wrapped the eyepiece.\n",
        json!({ "date": "2026-12-12", "kind": "diary" }),
    );
    (guide, diary)
}

fn page(f: &Fixture, name: &str) -> String {
    std::fs::read_to_string(f.root().join("Browse").join(name)).unwrap()
}

fn body(page: &str) -> &str {
    page.splitn(3, "---\n").nth(2).unwrap()
}

#[test]
fn each_topic_and_tag_gets_a_page_linking_to_its_documents() {
    let mut f = Fixture::new();
    club(&mut f);
    let made = f.ok("browse", json!({}));
    assert_eq!(made["written"], 3);
    assert_eq!(made["folder"], f.root().join("Browse").to_str().unwrap());
    assert_eq!(
        body(&page(&f, "Topics/Star Club.md")),
        "# Star Club\n\n\
         - [Field guide](../../Topics/Star%20Club/Field%20guide.md)\n\
         - [First frost](../../Diary/2026/12/2026-12-12%20First%20frost.md)\n"
    );
    assert_eq!(
        body(&page(&f, "Tags/night sky.md")),
        "# night sky\n\n- [Field guide](../../Topics/Star%20Club/Field%20guide.md)\n"
    );
    assert_eq!(
        body(&page(&f, "Index.md")),
        "# Browse\n\n## Tags\n\n- [night sky](Tags/night%20sky.md)\n\n\
         ## Topics\n\n- [Star Club](Topics/Star%20Club.md)\n"
    );
}

#[test]
fn every_link_on_a_page_leads_to_the_file() {
    let mut f = Fixture::new();
    let saved = f.save(
        "odd",
        "# 100% (a) #1 [x]\n\nText.\n",
        json!({ "topics": ["星の会"] }),
    );
    f.ok("browse", json!({}));
    let page = page(&f, "Topics/星の会.md");
    let target = page.rsplit_once("](").unwrap().1.trim_end();
    let target = target.strip_suffix(')').unwrap();
    assert!(!target.contains([' ', '(', ')', '#']));
    let mut bytes = Vec::new();
    let mut rest = target.as_bytes();
    while let Some((first, tail)) = rest.split_first() {
        if *first == b'%' {
            let hex = std::str::from_utf8(&tail[..2]).unwrap();
            bytes.push(u8::from_str_radix(hex, 16).unwrap());
            rest = &tail[2..];
        } else {
            bytes.push(*first);
            rest = tail;
        }
    }
    let target = String::from_utf8(bytes).unwrap();
    let file = f.root().join("Browse/Topics").join(target);
    assert_eq!(
        std::fs::canonicalize(file).unwrap(),
        std::fs::canonicalize(saved["path"].as_str().unwrap()).unwrap()
    );
}

#[test]
fn pages_are_not_documents() {
    let mut f = Fixture::new();
    let (guide, diary) = club(&mut f);
    f.ok("browse", json!({}));
    let refreshed = f.ok("refresh", json!({}));
    assert_eq!(refreshed["added"], json!([]));
    assert_eq!(f.ok("status", json!({}))["documents"], 2);
    let found = f.ok("search", json!({ "query": "Field guide" }));
    assert!(
        found["results"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| !r["relative_path"].as_str().unwrap().starts_with("Browse"))
    );
    let related = f.ok("related", json!({ "reference": guide["reference"] }));
    assert_eq!(related["backlinks"], json!([]));
    f.ok("read", json!({ "reference": diary["reference"] }));
}

#[test]
fn a_document_the_reader_keeps_under_browse_stays_a_document() {
    let mut f = Fixture::new();
    let path = f.root().join("Browse/Topics/Star Club.md");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "# My own page\n").unwrap();
    club(&mut f);
    let made = f.ok("browse", json!({}));
    assert_eq!(made["edited"], json!(["Browse/Topics/Star Club.md"]));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "# My own page\n");
    assert_eq!(f.ok("status", json!({}))["documents"], 3);
}

#[test]
fn a_page_saved_as_a_document_is_a_document() {
    let mut f = Fixture::new();
    club(&mut f);
    f.ok("browse", json!({}));
    let text = page(&f, "Topics/Star Club.md") + "\nMeet at the north gate.\n";
    let saved = f.save("p", &text, json!({ "destination": "Browse/Star Club.md" }));
    f.ok("refresh", json!({}));
    let found = f.ok("search", json!({ "query": "north gate" }));
    assert_eq!(
        references(&found),
        vec![saved["reference"].as_str().unwrap()]
    );
}

#[test]
fn a_refresh_updates_pages_once_there_are_some() {
    let mut f = Fixture::new();
    let (guide, _) = club(&mut f);
    assert_eq!(f.ok("refresh", json!({}))["browse"], Value::Null);
    assert!(!f.root().join("Browse").exists());
    f.ok("browse", json!({}));
    f.ok(
        "decide",
        json!({ "reference": guide["reference"], "facet": "topics", "value": "Star Club", "verdict": "reject" }),
    );
    let refreshed = f.ok("refresh", json!({}));
    assert_eq!(refreshed["browse"]["written"], 1);
    assert_eq!(refreshed["browse"]["unchanged"], 2);
    assert!(!page(&f, "Topics/Star Club.md").contains("Field guide"));
}

#[test]
fn a_page_without_documents_goes_away() {
    let mut f = Fixture::new();
    let (guide, _) = club(&mut f);
    f.ok("browse", json!({}));
    f.ok(
        "decide",
        json!({ "reference": guide["reference"], "facet": "tags", "value": "night sky", "verdict": "reject" }),
    );
    assert_eq!(f.ok("browse", json!({}))["removed"], 1);
    assert!(!f.root().join("Browse/Tags/night sky.md").exists());
}

#[test]
fn an_edited_page_is_kept_and_reported_until_it_is_deleted() {
    let mut f = Fixture::new();
    let (guide, _) = club(&mut f);
    f.ok("browse", json!({}));
    let path = f.root().join("Browse/Topics/Star Club.md");
    let edited = format!(
        "{}\nMeet at the north gate.\n",
        page(&f, "Topics/Star Club.md")
    );
    std::fs::write(&path, &edited).unwrap();
    let tag = f.root().join("Browse/Tags/night sky.md");
    let edited_tag = format!("{}\nMine.\n", page(&f, "Tags/night sky.md"));
    std::fs::write(&tag, &edited_tag).unwrap();
    f.ok(
        "decide",
        json!({ "reference": guide["reference"], "facet": "tags", "value": "night sky", "verdict": "reject" }),
    );
    let made = f.ok("browse", json!({}));
    assert_eq!(
        made["edited"],
        json!(["Browse/Tags/night sky.md", "Browse/Topics/Star Club.md"])
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);
    assert_eq!(std::fs::read_to_string(&tag).unwrap(), edited_tag);
    assert_eq!(f.ok("status", json!({}))["documents"], 2);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(f.ok("browse", json!({}))["written"], 1);
}

#[test]
fn an_alias_shares_the_page_of_its_topic() {
    let mut f = Fixture::new();
    club(&mut f);
    f.save("a", "# Rota\n\nThe SC rota.\n", json!({}));
    f.ok(
        "decide",
        json!({ "alias": { "topic": "Star Club", "alias": "SC rota" }, "verdict": "confirm" }),
    );
    f.ok("browse", json!({}));
    assert!(page(&f, "Topics/Star Club.md").contains("[Rota]"));
    assert!(!f.root().join("Browse/Topics/SC rota.md").exists());
}

#[cfg(unix)]
#[test]
fn pages_are_never_written_through_a_link() {
    let mut f = Fixture::new();
    club(&mut f);
    let outside = f.dir.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, f.root().join("Browse")).unwrap();
    assert_eq!(f.error_code("browse", json!({})), "invalid_destination");
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
}

#[test]
fn a_tag_whose_spelling_changes_only_in_case_keeps_its_page() {
    let mut f = Fixture::new();
    let saved = f.save("a", "# Note\n\nText.\n", json!({}));
    let tag = |value: &str, verdict: &str| json!({ "reference": saved["reference"], "facet": "tags", "value": value, "verdict": verdict });
    f.ok("decide", tag("Stars", "confirm"));
    f.ok("browse", json!({}));
    f.ok("decide", tag("Stars", "undo"));
    f.ok("decide", tag("STARS", "confirm"));
    f.ok("refresh", json!({}));
    let names: Vec<_> = std::fs::read_dir(f.root().join("Browse/Tags"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, vec!["STARS.md"]);
}

#[test]
fn pages_come_back_after_the_last_topic_was_rejected_for_a_while() {
    let mut f = Fixture::new();
    let own = f.root().join("Browse/Index.md");
    std::fs::create_dir_all(own.parent().unwrap()).unwrap();
    std::fs::write(&own, "# My own index\n").unwrap();
    let saved = f.save("a", "# Note\n\nText.\n", json!({ "topics": ["Lamps"] }));
    let topic = |verdict: &str| json!({ "reference": saved["reference"], "facet": "topics", "value": "Lamps", "verdict": verdict });
    f.ok("browse", json!({}));
    f.ok("decide", topic("reject"));
    f.ok("refresh", json!({}));
    assert!(!f.root().join("Browse/Topics/Lamps.md").exists());
    f.ok("decide", topic("undo"));
    f.ok("refresh", json!({}));
    assert!(page(&f, "Topics/Lamps.md").contains("[Note]"));
    assert_eq!(std::fs::read_to_string(own).unwrap(), "# My own index\n");
    assert!(page(&f, "Index 2.md").contains("Lamps"));
}

#[test]
fn deleting_the_folder_stops_the_pages() {
    let mut f = Fixture::new();
    club(&mut f);
    f.ok("browse", json!({}));
    std::fs::remove_dir_all(f.root().join("Browse")).unwrap();
    assert_eq!(f.ok("refresh", json!({}))["browse"], Value::Null);
    assert!(!f.root().join("Browse").exists());
}

#[cfg(unix)]
#[test]
fn a_refresh_reports_what_it_found_when_the_pages_cannot_be_updated() {
    let mut f = Fixture::new();
    let (guide, _) = club(&mut f);
    f.ok("browse", json!({}));
    let outside = f.dir.path().join("outside");
    std::fs::rename(f.root().join("Browse/Tags"), &outside).unwrap();
    std::os::unix::fs::symlink(&outside, f.root().join("Browse/Tags")).unwrap();
    std::fs::remove_file(guide["path"].as_str().unwrap()).unwrap();
    let diary = f.root().join("Diary/2026/12/2026-12-12 First frost.md");
    let tagged = std::fs::read_to_string(&diary).unwrap();
    std::fs::write(&diary, tagged.replacen("---\n", "---\ntags: [frost]\n", 1)).unwrap();
    let refreshed = f.ok("refresh", json!({}));
    assert_eq!(refreshed["removed"][0]["reference"], guide["reference"]);
    assert_eq!(refreshed["browse"]["error"]["code"], "invalid_destination");
}

#[cfg(unix)]
#[test]
fn an_unreadable_file_among_the_pages_is_left_alone() {
    use std::os::unix::fs::PermissionsExt;
    let mut f = Fixture::new();
    club(&mut f);
    f.ok("browse", json!({}));
    let locked = f.root().join("Browse/Tags/Private.md");
    std::fs::write(&locked, "# Private\n").unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let refreshed = f.ok("refresh", json!({}));
    assert_eq!(refreshed["browse"]["unchanged"], 3);
    assert_eq!(
        refreshed["unreadable"][0]["relative_path"],
        "Browse/Tags/Private.md"
    );
    assert!(locked.exists());
}
