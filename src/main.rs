#[cfg(feature = "local-search")]
use akasha_archive::install_model;
use akasha_archive::{Archive, ArchiveError, Paths};
use serde_json::{Deserializer, Value, json};
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;
use std::process::ExitCode;

const SKILL: &str = include_str!("../skills/akasha-archive/SKILL.md");

const USAGE: &str = "usage: akasha-archive <operation> [--record <name>] < requests.json
       akasha-archive install skills <dir>
       akasha-archive install model
       akasha-archive --version

operations: save read revise search similar related classify suggest decide
            move remove merge split trash restore purge vocabulary refresh
            embed browse propose repair status";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["install", rest @ ..] => install(rest),
        ["--version"] => version(),
        [op] if !op.starts_with('-') => serve(op, None),
        [op, "--record", name] if !op.starts_with('-') => serve(op, Some(name)),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn version() -> ExitCode {
    let version = env!("CARGO_PKG_VERSION");
    match writeln!(std::io::stdout(), "akasha-archive {version}") {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn install(args: &[&str]) -> ExitCode {
    let result = match args {
        ["skills", dir] => install_skills(Path::new(dir)).map(|()| "akasha-archive"),
        ["model"] => Paths::from_env().and_then(|paths| install_model(&paths)),
        _ => Err(ArchiveError::Malformed(
            "install takes `skills` and a directory, or `model`".into(),
        )),
    };
    let (response, code) = match result {
        Ok(name) => (json!({ "installed": [name] }), ExitCode::SUCCESS),
        Err(error) => (error.to_response(), ExitCode::FAILURE),
    };
    match writeln!(std::io::stdout(), "{response}") {
        Ok(()) => code,
        Err(_) => ExitCode::FAILURE,
    }
}

#[cfg(not(feature = "local-search"))]
fn install_model(_: &Paths) -> Result<&'static str, ArchiveError> {
    Err(ArchiveError::SemanticUnavailable)
}

fn install_skills(dir: &Path) -> Result<(), ArchiveError> {
    let folder = dir.join("akasha-archive");
    let target = folder.join("SKILL.md");
    match std::fs::read(&target) {
        Ok(existing) if existing == SKILL.as_bytes() => return Ok(()),
        Ok(_) => return Err(ArchiveError::SkillConflict),
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            return Err(ArchiveError::Install(e));
        }
        Err(_) => {}
    }
    std::fs::create_dir_all(&folder)
        .and_then(|()| std::fs::write(&target, SKILL))
        .map_err(ArchiveError::Install)
}

/// The option speaks for the requests that name no record themselves.
fn addressed(mut request: Value, record: Option<&str>) -> Value {
    if let (Some(record), Value::Object(fields)) = (record, &mut request) {
        fields
            .entry("record")
            .or_insert_with(|| Value::from(record));
    }
    request
}

fn serve(op: &str, record: Option<&str>) -> ExitCode {
    let mut out = BufWriter::new(std::io::stdout().lock());
    let mut archive = match Paths::from_env().and_then(Archive::open) {
        Ok(archive) => archive,
        Err(error) => {
            let _ = writeln!(out, "{}", error.to_response());
            return ExitCode::FAILURE;
        }
    };
    let mut failed = false;
    let mut answered = false;
    let stdin = BufReader::new(std::io::stdin().lock());
    for request in Deserializer::from_reader(stdin).into_iter::<Value>() {
        answered = true;
        let response = match request {
            Ok(request) => archive.handle(op, addressed(request, record)),
            Err(error) => {
                failed = true;
                let broken = if error.is_io() {
                    ArchiveError::Io(std::io::Error::other("reading the requests failed"))
                } else {
                    ArchiveError::Malformed(format!(
                        "the request stream broke at line {}, column {}",
                        error.line(),
                        error.column()
                    ))
                };
                let _ = writeln!(out, "{}", broken.to_response());
                break;
            }
        };
        failed |= response.get("error").is_some();
        if writeln!(out, "{response}")
            .and_then(|()| out.flush())
            .is_err()
        {
            return ExitCode::FAILURE;
        }
    }
    if !answered {
        let response = archive.handle(op, addressed(json!({}), record));
        failed |= response.get("error").is_some();
        let _ = writeln!(out, "{response}");
    }
    let _ = out.flush();
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
