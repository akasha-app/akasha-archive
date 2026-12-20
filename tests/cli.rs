use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Output, Stdio};

fn run(data: &std::path::Path, args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_akasha-archive"))
        .args(args)
        .env("AKASHA_DIR", data)
        .env_remove("AKASHA_HOME")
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

/// Kills a save after it wrote the document and before it answered: the
/// locked index holds it there.
fn interrupt_save(data: &std::path::Path, request: &Value, written: &std::path::Path) {
    use std::io::{BufRead, BufReader};
    let status = lines(&run(data, &["status"], ""));
    let index =
        std::path::Path::new(status[0]["index_dir"].as_str().unwrap()).join("index.sqlite3");
    let mut child = Command::new(env!("CARGO_BIN_EXE_akasha-archive"))
        .arg("save")
        .env("AKASHA_DIR", data)
        .env_remove("AKASHA_HOME")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let first = json!({ "key": "first", "text": "# First\n" });
    writeln!(stdin, "{first}").unwrap();
    stdout.read_line(&mut String::new()).unwrap();
    let lock = rusqlite::Connection::open(index).unwrap();
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    writeln!(stdin, "{request}").unwrap();
    let started = std::time::Instant::now();
    while !written.exists() {
        assert!(started.elapsed().as_secs() < 4, "the save wrote nothing");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    let mut answer = String::new();
    stdout.read_line(&mut answer).unwrap();
    assert_eq!(answer, "", "the save answered before it was interrupted");
}

#[cfg(not(feature = "local-search"))]
#[test]
fn a_build_without_embeddings_says_the_model_cannot_be_used() {
    let dir = tempfile::tempdir().unwrap();
    let output = run(dir.path(), &["install", "model"], "");
    assert!(!output.status.success());
    assert_eq!(lines(&output)[0]["error"]["code"], "semantic_unavailable");
}

#[cfg(feature = "local-search")]
#[test]
fn installing_the_model_refuses_files_that_are_not_the_expected_ones() {
    let dir = tempfile::tempdir().unwrap();
    let model = dir
        .path()
        .join("archive/cache/models")
        .join("multilingual-e5-small-int8");
    std::fs::create_dir_all(&model).unwrap();
    std::fs::write(model.join("model.onnx"), "not a model").unwrap();
    std::fs::write(model.join("tokenizer.json"), "{}").unwrap();
    let output = run(dir.path(), &["install", "model"], "");
    assert!(!output.status.success());
    assert_eq!(lines(&output)[0]["error"]["code"], "install_error");
    // A lookup goes on with text alone.
    run(
        dir.path(),
        &["save"],
        r##"{"key": "k", "text": "# Note\n\nA scarf.\n"}"##,
    );
    let output = run(dir.path(), &["search"], r#"{"query": "scarf"}"#);
    let found = &lines(&output)[0];
    assert_eq!(found["results"].as_array().unwrap().len(), 1);
    assert_eq!(found["sources"]["semantic"], "unavailable");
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
    assert!(dir.path().join("archive/data/Inbox/Note.md").exists());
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
fn an_empty_or_relative_akasha_dir_is_an_error_and_no_fallback() {
    for value in ["", "relative/path"] {
        let output = run(std::path::Path::new(value), &["status"], "");
        assert!(!output.status.success());
        assert_eq!(lines(&output)[0]["error"]["code"], "invalid_configuration");
    }
}

#[test]
fn the_folder_lies_in_the_home_directory_akasha_hands_over_unless_one_is_set() {
    let dir = tempfile::tempdir().unwrap();
    let notes = dir.path().join("notes");
    std::fs::create_dir(&notes).unwrap();
    let folder = dir.path().join(".local/share/akasha/archive");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("config.toml"), "data = \"~/notes\"\n").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_akasha-archive"))
        .arg("status")
        .env_remove("AKASHA_DIR")
        .env("AKASHA_HOME", dir.path())
        .env("HOME", dir.path().join("empty"))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(
        lines(&output)[0]["archive_dir"],
        notes.to_str().unwrap(),
        "{output:?}"
    );
}

#[test]
fn install_skills_writes_the_skill_and_skips_identical_files() {
    let dir = tempfile::tempdir().unwrap();
    let skills = dir.path().join("skills");
    let skills_arg = skills.to_str().unwrap();
    let first = run(dir.path(), &["install", "skills", skills_arg], "");
    assert!(first.status.success(), "{first:?}");
    assert_eq!(
        lines(&first),
        vec![json!({ "installed": ["akasha-archive"] })]
    );
    let skill = skills.join("akasha-archive/SKILL.md");
    assert!(
        std::fs::read_to_string(&skill)
            .unwrap()
            .starts_with("---\nname: akasha-archive")
    );
    let again = run(dir.path(), &["install", "skills", skills_arg], "");
    assert!(again.status.success());
    assert_eq!(lines(&again), lines(&first));
    std::fs::write(&skill, "edited").unwrap();
    let conflict = run(dir.path(), &["install", "skills", skills_arg], "");
    assert!(!conflict.status.success());
    assert_eq!(lines(&conflict)[0]["error"]["code"], "skill_conflict");
    assert_eq!(std::fs::read_to_string(&skill).unwrap(), "edited");
}

#[test]
fn a_response_arrives_before_stdin_closes() {
    use std::io::{BufRead, BufReader};
    let dir = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_akasha-archive"))
        .arg("status")
        .env("AKASHA_DIR", dir.path())
        .env_remove("AKASHA_HOME")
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

#[test]
fn repeating_an_interrupted_save_returns_the_document_it_wrote_without_a_copy() {
    let dir = tempfile::tempdir().unwrap();
    let inbox = dir.path().join("archive/data/Inbox");
    let request = json!({ "key": "k", "text": "# Note\n\nBody.\n", "tags": ["frost"] });
    interrupt_save(dir.path(), &request, &inbox.join("Note.md"));
    let again = lines(&run(dir.path(), &["save"], &request.to_string()));
    assert_eq!(again[0]["relative_path"], "Inbox/Note.md", "{again:?}");
    assert_eq!(again[0]["repeat"], true);
    assert!(!inbox.join("Note 2.md").exists());
    let read = json!({ "reference": again[0]["reference"] }).to_string();
    let read = lines(&run(dir.path(), &["read"], &read));
    assert_eq!(read[0]["version"], again[0]["version"]);
    assert_eq!(read[0]["classification"]["tags"][0]["value"], "frost");
}

#[test]
fn an_interrupted_save_is_found_where_it_was_moved_and_keeps_its_key() {
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("archive/data");
    let request = json!({ "key": "k", "text": "# Note\n\nBody.\n" });
    interrupt_save(dir.path(), &request, &archive.join("Inbox/Note.md"));
    std::fs::rename(archive.join("Inbox/Note.md"), archive.join("Moved.md")).unwrap();
    let other = json!({ "key": "k", "text": "# Other\n" }).to_string();
    let refused = lines(&run(dir.path(), &["save"], &other));
    assert_eq!(refused[0]["error"]["code"], "key_reused");
    let again = lines(&run(dir.path(), &["save"], &request.to_string()));
    assert_eq!(again[0]["relative_path"], "Moved.md");
    assert!(!archive.join("Inbox/Note.md").exists());
}

#[cfg(unix)]
#[test]
fn an_interrupted_save_is_not_written_again_while_its_document_cannot_be_read() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let inbox = dir.path().join("archive/data/Inbox");
    let note = inbox.join("Note.md");
    let request = json!({ "key": "k", "text": "# Note\n\nBody.\n" });
    interrupt_save(dir.path(), &request, &note);
    let mode = |mode| std::fs::set_permissions(&note, PermissionsExt::from_mode(mode)).unwrap();
    mode(0o000);
    let refused = lines(&run(dir.path(), &["save"], &request.to_string()));
    mode(0o600);
    assert_eq!(refused[0]["error"]["code"], "unreadable", "{refused:?}");
    assert!(!inbox.join("Note 2.md").exists());
    let again = lines(&run(dir.path(), &["save"], &request.to_string()));
    assert_eq!(again[0]["relative_path"], "Inbox/Note.md");
    assert_eq!(again[0]["repeat"], true);
}

#[test]
fn another_operation_cannot_take_the_key_of_an_interrupted_save() {
    let dir = tempfile::tempdir().unwrap();
    let request = json!({ "key": "k", "text": "# Note\n\nBody.\n" });
    let note = dir.path().join("archive/data/Inbox/Note.md");
    interrupt_save(dir.path(), &request, &note);
    let other = json!({
        "key": "k",
        "verdict": "confirm",
        "alias": { "topic": "Star Club", "alias": "sc" },
    });
    let refused = lines(&run(dir.path(), &["decide"], &other.to_string()));
    assert_eq!(refused[0]["error"]["code"], "key_reused", "{refused:?}");
    let again = lines(&run(dir.path(), &["save"], &request.to_string()));
    assert_eq!(again[0]["relative_path"], "Inbox/Note.md", "{again:?}");
}

#[test]
fn an_install_that_cannot_write_or_names_no_directory_answers_with_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("file");
    std::fs::write(&file, "").unwrap();
    for (args, code) in [
        (
            vec!["install", "skills", file.to_str().unwrap()],
            "install_error",
        ),
        (vec!["install", "skills"], "malformed_request"),
        (vec!["install"], "malformed_request"),
    ] {
        let output = run(dir.path(), &args, "");
        assert!(!output.status.success());
        let responses = lines(&output);
        assert_eq!(responses.len(), 1, "{args:?}");
        assert_eq!(responses[0]["error"]["code"], code);
    }
}

#[test]
fn the_version_is_printed_without_touching_the_archive() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let output = run(&data, &["--version"], "");
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("akasha-archive {}\n", env!("CARGO_PKG_VERSION"))
    );
    assert!(!data.exists());
}
