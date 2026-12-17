use akasha_archive::{Archive, ArchiveError, Paths};
use serde_json::{Deserializer, Value};
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;
use std::process::ExitCode;

const SKILL: &str = include_str!("../skills/akasha-archive/SKILL.md");

const USAGE: &str = "usage: akasha-archive <operation> < requests.json
       akasha-archive install skills <dir>

operations: save read revise search similar related classify suggest decide
            move vocabulary refresh status";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["install", "skills", dir] => install_skills(Path::new(dir)),
        [op] if !op.starts_with('-') => serve(op),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn install_skills(dir: &Path) -> ExitCode {
    let target = dir.join("akasha-archive").join("SKILL.md");
    match std::fs::read(&target) {
        Ok(existing) if existing == SKILL.as_bytes() => {
            eprintln!("unchanged: {}", target.display());
            return ExitCode::SUCCESS;
        }
        Ok(_) => {
            eprintln!(
                "refusing to overwrite an edited skill: {}",
                target.display()
            );
            return ExitCode::FAILURE;
        }
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            eprintln!("cannot read {}: {e}", target.display());
            return ExitCode::FAILURE;
        }
        Err(_) => {}
    }
    let written = target
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&target, SKILL));
    match written {
        Ok(()) => {
            eprintln!("installed: {}", target.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("cannot write {}: {e}", target.display());
            ExitCode::FAILURE
        }
    }
}

fn serve(op: &str) -> ExitCode {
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
            Ok(request) => archive.handle(op, request),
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
        let response = archive.handle(op, Value::Object(Default::default()));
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
