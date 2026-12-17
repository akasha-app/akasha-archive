use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Output, Stdio};

fn run(data: &std::path::Path, args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_akasha-archive"))
        .args(args)
        .env("AKASHA_DATA", data)
        .env_remove("AKASHA_ARCHIVE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn lines(output: &Output) -> Vec<Value> {
    String::from_utf8(output.stdout.clone())
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

#[test]
fn one_request_gets_one_response_line_and_exit_zero() {
    let dir = tempfile::tempdir().unwrap();
    let output = run(
        dir.path(),
        &["save"],
        &json!({ "key": "k", "text": "# Note\n\nBody.\n" }).to_string(),
    );
    assert!(output.status.success());
    let responses = lines(&output);
    assert_eq!(responses.len(), 1);
    assert_eq!(responses[0]["relative_path"], "Inbox/Note.md");
    assert!(dir.path().join("archive/Inbox/Note.md").exists());
}

#[test]
fn a_stream_answers_every_request_in_order_and_exits_nonzero_if_one_failed() {
    let dir = tempfile::tempdir().unwrap();
    let stream = [
        json!({ "key": "a", "text": "# A\n\nalpha words\n" }).to_string(),
        json!({ "text": "# missing key\n" }).to_string(),
        json!({ "key": "b", "text": "# B\n\nbeta words\n" }).to_string(),
    ]
    .join("\n");
    let output = run(dir.path(), &["save"], &stream);
    assert!(!output.status.success());
    let responses = lines(&output);
    assert_eq!(responses.len(), 3);
    assert_eq!(responses[0]["relative_path"], "Inbox/A.md");
    assert_eq!(responses[1]["error"]["code"], "malformed_request");
    assert_eq!(responses[2]["relative_path"], "Inbox/B.md");
}

#[test]
fn a_broken_stream_answers_what_it_read_and_reports_the_break() {
    let dir = tempfile::tempdir().unwrap();
    let stream = format!("{}\n{{\"key\": ", json!({ "key": "a", "text": "# A\n" }));
    let output = run(dir.path(), &["save"], &stream);
    assert!(!output.status.success());
    let responses = lines(&output);
    assert_eq!(responses.len(), 2);
    assert_eq!(responses[1]["error"]["code"], "malformed_request");
}

#[test]
fn errors_never_echo_document_text() {
    let dir = tempfile::tempdir().unwrap();
    run(
        dir.path(),
        &["save"],
        &json!({ "key": "k", "text": "# Secret plan\n" }).to_string(),
    );
    let output = run(
        dir.path(),
        &["save"],
        &json!({ "key": "k", "text": "# Another secret plan\n" }).to_string(),
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("key_reused"));
    assert!(!stdout.contains("secret"));
}

#[test]
fn a_relative_data_root_fails() {
    let output = Command::new(env!("CARGO_BIN_EXE_akasha-archive"))
        .arg("status")
        .env("AKASHA_DATA", "relative/path")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!output.status.success());
}

#[test]
fn install_skills_writes_the_skill_and_skips_identical_files() {
    let dir = tempfile::tempdir().unwrap();
    let skills = dir.path().join("skills");
    let skills_arg = skills.to_str().unwrap();
    let first = run(dir.path(), &["install", "skills", skills_arg], "");
    assert!(first.status.success(), "{first:?}");
    let skill = skills.join("akasha-archive/SKILL.md");
    assert!(
        std::fs::read_to_string(&skill)
            .unwrap()
            .starts_with("---\nname: akasha-archive")
    );
    let again = run(dir.path(), &["install", "skills", skills_arg], "");
    assert!(again.status.success());
    std::fs::write(&skill, "edited").unwrap();
    let conflict = run(dir.path(), &["install", "skills", skills_arg], "");
    assert!(!conflict.status.success());
    assert_eq!(std::fs::read_to_string(&skill).unwrap(), "edited");
}

#[test]
fn a_response_arrives_before_stdin_closes() {
    use std::io::{BufRead, BufReader};
    let dir = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_akasha-archive"))
        .arg("status")
        .env("AKASHA_DATA", dir.path())
        .env_remove("AKASHA_ARCHIVE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"{}\n").unwrap();
    stdin.flush().unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let response: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(response["retry_period_days"], 30);
    drop(stdin);
    assert!(child.wait().unwrap().success());
}
