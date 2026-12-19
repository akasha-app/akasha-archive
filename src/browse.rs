use crate::error::Result;
use crate::text::{self, file_name, normalize, sha256_hex};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

pub(crate) const FOLDER: &str = "Browse";

/// Marks a page as generated and holds the digest of its text, which shows
/// whether someone edited it since.
const FIELD: &str = "akasha-browse";

/// Leads to every other page. It is there even when no document has a topic
/// or tag, so a refresh can tell that someone asked for the pages. A file
/// of the reader's own keeps the name, and the page gets another one.
fn index(root: &Path) -> Result<PathBuf> {
    let folder = Path::new(FOLDER);
    let mut path = folder.join("Index.md");
    let mut n = 2;
    while match std::fs::symlink_metadata(root.join(&path)) {
        Ok(found) => !found.is_file() || !holds_page(&root.join(&path)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(e.into()),
    } {
        path = folder.join(format!("Index {n}.md"));
        n += 1;
    }
    Ok(path)
}

/// The documents of each topic and tag, waiting to become pages.
#[derive(Default)]
pub(crate) struct Lists {
    lists: BTreeMap<(&'static str, String), List>,
}

struct List {
    name: String,
    /// Title and path.
    entries: Vec<(String, String)>,
}

impl Lists {
    pub fn add(&mut self, group: &'static str, name: &str, title: &str, path: &str) {
        self.lists
            .entry((group, normalize(name)))
            .or_insert_with(|| List {
                name: name.to_string(),
                entries: Vec::new(),
            })
            .entries
            .push((title.to_string(), path.to_string()));
    }

    /// Each page's path in the archive and its content.
    pub fn pages(self, root: &Path) -> Result<BTreeMap<PathBuf, String>> {
        let mut pages = BTreeMap::new();
        let mut taken = HashSet::new();
        let mut index = "# Browse\n".to_string();
        let mut listed = None;
        for ((group, _), list) in self.lists {
            let stem = file_name(&list.name);
            let mut name = stem.clone();
            let mut n = 2;
            // Names that differ only in case share a file on some systems.
            while !taken.insert((group, normalize(&name))) {
                name = format!("{stem} {n}");
                n += 1;
            }
            let file = format!("{name}.md");
            index.push_str(&match listed {
                Some(listed) if listed == group => String::new(),
                _ => format!("\n## {group}\n\n"),
            });
            listed = Some(group);
            index.push_str(&format!(
                "- [{}]({group}/{})\n",
                label(&list.name),
                encoded(&file)
            ));
            pages.insert(Path::new(FOLDER).join(group).join(file), page(list));
        }
        pages.insert(self::index(root)?, marked(&index));
        Ok(pages)
    }
}

fn label(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('[', "\\[")
        .replace(']', "\\]")
}

fn marked(body: &str) -> String {
    format!("---\n{FIELD}: {}\n---\n{body}", sha256_hex(body.as_bytes()))
}

fn page(mut list: List) -> String {
    list.entries
        .sort_by_cached_key(|(title, path)| (normalize(title), path.clone()));
    let mut body = format!("# {}\n\n", list.name);
    for (title, path) in &list.entries {
        body.push_str(&format!("- [{}](../../{})\n", label(title), encoded(path)));
    }
    marked(&body)
}

/// The path as the target of a Markdown link. Letters of any script stay
/// readable.
fn encoded(path: &str) -> String {
    let mut out = String::new();
    for c in path.chars() {
        if c.is_whitespace() || c.is_control() || "%()<>#?\\\"".contains(c) {
            let mut bytes = [0; 4];
            for byte in c.encode_utf8(&mut bytes).bytes() {
                out.push_str(&format!("%{byte:02X}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Whether the file is a page this module wrote, edited or not.
pub(crate) fn is_page(relative: &str, bytes: &[u8]) -> bool {
    relative
        .split_once('/')
        .is_some_and(|(folder, _)| folder.eq_ignore_ascii_case(FOLDER))
        && text::field(text::parse(&String::from_utf8_lossy(bytes)).front, FIELD).is_some()
        && text::written_identity(bytes).is_none()
}

/// A file nobody can read is not known to be a page, so it is left alone.
fn holds_page(path: &Path) -> bool {
    std::fs::read(path).is_ok_and(|bytes| is_page(&format!("{FOLDER}/"), &bytes))
}

fn is_untouched(bytes: &[u8]) -> bool {
    let content = String::from_utf8_lossy(bytes);
    let parsed = text::parse(&content);
    parsed.front
        == Some(&format!(
            "{FIELD}: {}\n",
            sha256_hex(parsed.body.as_bytes())
        ))
}

pub(crate) enum Existing {
    Nothing,
    /// A page as it was written, with its content.
    Untouched(Vec<u8>),
    /// An edited page, or a file of the reader's own.
    Kept,
}

pub(crate) fn existing(path: &Path) -> Result<Existing> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Existing::Nothing),
        Err(e) => Err(e.into()),
        Ok(found) if !found.is_file() => Ok(Existing::Kept),
        Ok(_) => Ok(match std::fs::read(path) {
            Ok(bytes) if is_untouched(&bytes) => Existing::Untouched(bytes),
            _ => Existing::Kept,
        }),
    }
}

/// The pages on disk, edited ones included, as paths in the archive.
pub(crate) fn written(root: &Path) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for folder in ["", "Topics", "Tags"] {
        let folder = Path::new(FOLDER).join(folder);
        let linked = |path: &Path| {
            std::fs::symlink_metadata(root.join(path)).is_ok_and(|m| m.file_type().is_symlink())
        };
        if linked(Path::new(FOLDER)) || linked(&folder) {
            continue;
        }
        let entries = match std::fs::read_dir(root.join(&folder)) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        };
        for entry in entries {
            let entry = entry?;
            let relative = folder.join(entry.file_name());
            if entry.file_type()?.is_file() && holds_page(&entry.path()) {
                found.push(relative);
            }
        }
    }
    found.sort();
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_targets_keep_letters_and_encode_what_would_end_the_link() {
        assert_eq!(
            encoded("Topics/星の会/a (b) 50%.md"),
            "Topics/星の会/a%20%28b%29%2050%25.md"
        );
    }

    #[test]
    fn names_that_would_share_a_file_get_files_of_their_own() {
        let mut lists = Lists::default();
        lists.add("Topics", "a/b", "One", "One.md");
        lists.add("Topics", "A-B", "Two", "Two.md");
        lists.add("Tags", "a/b", "Three", "Three.md");
        let root = tempfile::tempdir().unwrap();
        let pages = lists.pages(root.path()).unwrap();
        let paths: Vec<_> = pages.keys().map(|p| p.to_string_lossy()).collect();
        assert_eq!(
            paths
                .iter()
                .map(|p| p.replace('\\', "/"))
                .collect::<Vec<_>>(),
            vec![
                "Browse/Index.md",
                "Browse/Tags/a-b.md",
                "Browse/Topics/A-B.md",
                "Browse/Topics/a-b 2.md"
            ]
        );
    }
}
