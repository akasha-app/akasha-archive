//! What the person set in `archive/config.toml`.
use crate::error::{ArchiveError, Result};
use crate::paths::Paths;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

pub(crate) struct Settings {
    /// Where the documents are.
    pub data: PathBuf,
    /// Folders another Archive writes, by the names the person gave them.
    pub references: BTreeMap<String, PathBuf>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    data: Option<String>,
    #[serde(default)]
    references: BTreeMap<String, String>,
}

/// Follows links as far as the path exists, so that two spellings of a
/// folder compare equal before it is created.
fn resolved(path: &Path) -> PathBuf {
    match (path.canonicalize(), path.parent(), path.file_name()) {
        (Ok(path), _, _) => path,
        (_, Some(parent), Some(name)) => resolved(parent).join(name),
        // It ends in `..`, below a folder that is yet to be created.
        (_, Some(parent), None) => {
            let mut path = resolved(parent);
            path.pop();
            path
        }
        _ => path.to_path_buf(),
    }
}

fn meet(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

/// `data` is no name, so that a `data` written below the table of references
/// by mistake is noticed.
fn is_name(name: &str) -> bool {
    let allowed = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    !name.is_empty() && name != "data" && name.bytes().all(allowed)
}

/// Says what is wrong without quoting the file, whose text is the person's.
fn unusable(problem: &str) -> ArchiveError {
    ArchiveError::Configuration(format!("archive/config.toml: {problem}"))
}

fn folder(written: &str, home: &Path) -> Result<PathBuf> {
    let path = match written.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => PathBuf::from(written),
    };
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(unusable("a path must be absolute or begin with ~/"))
    }
}

impl Settings {
    pub fn read(paths: &Paths) -> Result<Self> {
        let written = match std::fs::read_to_string(paths.settings()) {
            // The parser's own message quotes the line it stopped at.
            Ok(text) => toml::from_str(&text)
                .map_err(|_| unusable("not TOML with `data` and `[references]` alone"))?,
            Err(e) if e.kind() == ErrorKind::NotFound => Written::default(),
            Err(_) => return Err(unusable("the file cannot be read")),
        };
        let own = paths.own_data();
        let data = match written.data {
            Some(data) => folder(&data, paths.home())?,
            None => own.clone(),
        };
        let mut references = BTreeMap::new();
        for (name, path) in written.references {
            if !is_name(&name) {
                return Err(unusable(
                    "the name of a reference has lowercase letters, digits and - alone, and is not `data`",
                ));
            }
            references.insert(name, folder(&path, paths.home())?);
        }
        let settings = Self { data, references };
        settings.keep_apart(paths.akasha(), &own)?;
        Ok(settings)
    }

    fn keep_apart(&self, akasha: &Path, own: &Path) -> Result<()> {
        let akasha = resolved(akasha);
        let data = resolved(&self.data);
        if data != resolved(own) {
            if !data.is_dir() {
                return Err(unusable("the folder for `data` does not exist"));
            }
            if meet(&data, &akasha) {
                return Err(unusable("`data` meets the directory of Akasha"));
            }
        }
        let mut others = vec![data];
        for reference in self.references.values().map(|path| resolved(path)) {
            if meet(&reference, &akasha) {
                return Err(unusable("a reference meets the directory of Akasha"));
            }
            if others.iter().any(|other| meet(other, &reference)) {
                return Err(unusable("two folders are the same or one holds the other"));
            }
            others.push(reference);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Examples {
        right: Vec<Right>,
        wrong: Vec<Wrong>,
    }

    #[derive(Deserialize)]
    struct Right {
        why: String,
        file: String,
        data: String,
        #[serde(default)]
        references: BTreeMap<String, String>,
    }

    #[derive(Deserialize)]
    struct Wrong {
        why: String,
        file: String,
    }

    /// The directory the examples describe.
    struct Place {
        dir: tempfile::TempDir,
    }

    impl Place {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            for folder in ["akasha/archive", "me/notes", "shared/one", "shared/two"] {
                std::fs::create_dir_all(dir.path().join(folder)).unwrap();
            }
            let (shared, link) = (dir.path().join("shared"), dir.path().join("link"));
            #[cfg(unix)]
            std::os::unix::fs::symlink(shared, link).unwrap();
            #[cfg(windows)]
            std::os::windows::fs::symlink_dir(shared, link).unwrap();
            Self { dir }
        }

        fn here(&self, text: &str) -> String {
            // A backslash would begin an escape in the string of the example.
            let dir = self.dir.path().to_str().unwrap().replace('\\', "/");
            text.replace("DIR", &dir).replace("COMPONENT", "archive")
        }

        fn read(&self, file: &str) -> Result<Settings> {
            let dir = self.dir.path();
            let paths = Paths::new(dir.join("akasha"), dir.join("me"));
            std::fs::write(paths.settings(), self.here(file)).unwrap();
            Settings::read(&paths)
        }
    }

    fn examples() -> Examples {
        toml::from_str(include_str!("../tests/config-examples.toml")).unwrap()
    }

    #[test]
    fn right_settings_name_the_folders_they_say() {
        let place = Place::new();
        for example in examples().right {
            let settings = place
                .read(&example.file)
                .unwrap_or_else(|error| panic!("{}: {error}", example.why));
            let expected = |path: &str| PathBuf::from(place.here(path));
            assert_eq!(settings.data, expected(&example.data), "{}", example.why);
            let references: BTreeMap<String, PathBuf> = example
                .references
                .iter()
                .map(|(name, path)| (name.clone(), expected(path)))
                .collect();
            assert_eq!(settings.references, references, "{}", example.why);
        }
    }

    #[test]
    fn wrong_settings_are_refused_in_words_that_quote_nothing_of_them() {
        let place = Place::new();
        for example in examples().wrong {
            let Err(error) = place.read(&example.file) else {
                panic!("accepted: {}", example.why);
            };
            assert_eq!(error.code(), "invalid_configuration", "{}", example.why);
            let message = error.to_string();
            for quoted in ["shared", "notes", "away", "rivate", "dta", "a/b"] {
                assert!(!message.contains(quoted), "{}: {message}", example.why);
            }
        }
    }
}
