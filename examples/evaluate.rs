use akasha_archive::{Archive, LocalModel, Paths};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

#[derive(Deserialize)]
struct Case {
    task: String,
    half: String,
    query: String,
    wanted: Vec<String>,
}

#[derive(Default)]
struct Tally {
    tasks: usize,
    first: usize,
    among_five: usize,
    returned: Vec<usize>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let installed = Paths::from_env()?;
    let dir = tempfile::tempdir()?;
    let paths = Paths::new(dir.path().join("data"), dir.path().join("archive"));
    let model = LocalModel::installed(&installed).ok_or("run `install model` first")?;
    let mut archive = Archive::open_with(paths, Some(Box::new(model)))?;
    let mut keys: HashMap<String, String> = HashMap::new();
    for line in include_str!("../evaluation/collection.jsonl").lines() {
        let request: Value = serde_json::from_str(line)?;
        let name = request["key"].as_str().unwrap_or_default().to_string();
        let saved = archive.handle("save", request);
        let reference = saved["reference"].as_str().ok_or("a save failed")?;
        keys.insert(reference.to_string(), name);
    }
    archive.handle("embed", json!({}));
    let cases: Vec<Case> = serde_json::from_str(include_str!("../evaluation/cases.json"))?;
    let mut tallies: BTreeMap<(String, String, &str), Tally> = BTreeMap::new();
    for case in &cases {
        let mut ranks = Vec::new();
        for mode in ["text", "semantic", "both"] {
            let mut request = json!({ "query": case.query, "limit": 100 });
            if mode != "both" {
                request["mode"] = json!(mode);
            }
            let found = archive.handle("search", request);
            let results = found["results"].as_array().ok_or("a search failed")?;
            let rank = results.iter().position(|r| {
                let key = r["reference"].as_str().and_then(|id| keys.get(id));
                key.is_some_and(|name| case.wanted.contains(name))
            });
            let tally = tallies
                .entry((case.half.clone(), case.task.clone(), mode))
                .or_default();
            tally.tasks += 1;
            tally.first += usize::from(rank == Some(0));
            tally.among_five += usize::from(rank.is_some_and(|r| r < 5));
            tally.returned.push(results.len());
            let rank = rank.map_or("-".into(), |rank| (rank + 1).to_string());
            ranks.push(format!("{mode} {rank}/{}", results.len()));
        }
        // The half that decides is only summed up, so that nobody tunes to it.
        if case.half == "tune" {
            println!("{:12} {:38} {}", case.task, ranks.join("  "), case.query);
        }
    }
    println!("\nhalf  task         mode     first  top5  tasks  typical results");
    for ((half, task, mode), mut tally) in tallies {
        tally.returned.sort();
        println!(
            "{half:5} {task:12} {mode:8} {:5} {:5} {:6}  {}",
            tally.first,
            tally.among_five,
            tally.tasks,
            tally.returned[tally.returned.len() / 2]
        );
    }
    Ok(())
}
