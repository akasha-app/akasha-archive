use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

pub(crate) const ID_FIELD: &str = "akasha-id";

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub(crate) fn normalize(text: &str) -> String {
    text.nfkc().flat_map(char::to_lowercase).collect()
}

pub(crate) struct Normalized {
    pub text: String,
    offsets: Vec<usize>,
}

impl Normalized {
    pub fn new(original: &str) -> Self {
        let mut text = String::new();
        let mut offsets = Vec::new();
        for (offset, c) in original.char_indices() {
            for n in std::iter::once(c).nfkc().flat_map(char::to_lowercase) {
                text.push(n);
                offsets.push(offset);
            }
        }
        Self { text, offsets }
    }

    fn original_offset(&self, char_index: usize, original: &str) -> usize {
        self.offsets
            .get(char_index)
            .copied()
            .unwrap_or(original.len())
    }
}

pub(crate) fn excerpt(original: &str, needles: &[String]) -> String {
    const CONTEXT: usize = 60;
    let normalized = Normalized::new(original);
    let found = needles
        .iter()
        .filter(|n| !n.is_empty())
        .find_map(|n| normalized.text.find(n.as_str()).map(|b| (b, n)));
    let (start_char, end_char) = match found {
        Some((byte, needle)) => {
            let start = normalized.text[..byte].chars().count();
            (start, start + needle.chars().count())
        }
        None => (0, 0),
    };
    let from = start_char.saturating_sub(CONTEXT);
    let to = end_char + CONTEXT;
    let begin = normalized.original_offset(from, original);
    let end = normalized.original_offset(to, original);
    let mut snippet = original[begin..end]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if begin > 0 {
        snippet.insert(0, '…');
    }
    if end < original.len() {
        snippet.push('…');
    }
    snippet
}

pub(crate) fn trigrams(text: &str) -> HashSet<String> {
    let squeezed = normalize(text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let chars: Vec<char> = squeezed.chars().collect();
    chars.windows(3).map(|w| w.iter().collect()).collect()
}

pub(crate) fn dice(a: &HashSet<String>, b: &HashSet<String>) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    2.0 * a.intersection(b).count() as f64 / (a.len() + b.len()) as f64
}

pub(crate) struct Parsed<'a> {
    pub front: Option<&'a str>,
    pub body: &'a str,
}

pub(crate) fn parse(text: &str) -> Parsed<'_> {
    if let Some(rest) = text.strip_prefix("---\n") {
        let mut offset = 0;
        for line in rest.split_inclusive('\n') {
            if line.trim_end_matches(['\n', '\r']) == "---" {
                let front = &rest[..offset];
                let body = &rest[offset + line.len()..];
                return Parsed {
                    front: Some(front),
                    body,
                };
            }
            offset += line.len();
        }
    }
    Parsed {
        front: None,
        body: text,
    }
}

pub(crate) fn written_identity(bytes: &[u8]) -> Option<String> {
    let source = String::from_utf8_lossy(bytes);
    field(parse(&source).front, ID_FIELD).filter(|id| !id.is_empty())
}

pub(crate) fn field(front: Option<&str>, key: &str) -> Option<String> {
    front?.lines().find_map(|line| {
        let (k, v) = line.split_once(':')?;
        (k.trim() == key).then(|| unquote(v.trim()).to_string())
    })
}

struct Entry {
    key: Option<String>,
    lines: Vec<String>,
}

fn top_key(line: &str) -> Option<String> {
    if line.starts_with([' ', '\t', '-', '#']) {
        return None;
    }
    let (key, _) = line.split_once(':')?;
    let key = key.trim();
    (!key.is_empty()).then(|| key.to_string())
}

fn entries(front: Option<&str>) -> Vec<Entry> {
    let mut found: Vec<Entry> = Vec::new();
    for line in front.unwrap_or_default().lines() {
        match (top_key(line), found.last_mut()) {
            (None, Some(entry)) => entry.lines.push(line.to_string()),
            (key, _) => found.push(Entry {
                key,
                lines: vec![line.to_string()],
            }),
        }
    }
    found
}

pub(crate) fn blocks(front: Option<&str>) -> Vec<(String, String)> {
    entries(front)
        .into_iter()
        .filter_map(|entry| Some((entry.key?, entry.lines.join("\n"))))
        .collect()
}

pub(crate) fn list_field(front: Option<&str>, key: &str) -> Vec<String> {
    field(front, key)
        .map(|value| {
            value
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split(',')
                .map(|item| unquote(item.trim()).to_string())
                .filter(|item| !item.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn unquote(value: &str) -> &str {
    value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
        .unwrap_or(value)
}

pub(crate) fn with_fields(text: &str, fields: &[(&str, Option<&str>)]) -> String {
    let edits: Vec<(&str, Option<String>)> = fields
        .iter()
        .map(|(key, value)| (*key, value.map(|v| format!("{key}: {v}"))))
        .collect();
    with_blocks(text, &edits)
}

pub(crate) fn with_blocks(text: &str, edits: &[(&str, Option<String>)]) -> String {
    let parsed = parse(text);
    let mut kept = entries(parsed.front);
    let mut inserted = Vec::new();
    for (key, block) in edits {
        let position = kept.iter().position(|e| e.key.as_deref() == Some(*key));
        match (position, block) {
            (Some(i), Some(block)) => kept[i].lines = vec![block.clone()],
            (Some(i), None) => {
                kept.remove(i);
            }
            (None, Some(block)) => inserted.push(block.clone()),
            (None, None) => {}
        }
    }
    inserted.extend(kept.into_iter().flat_map(|e| e.lines));
    if inserted.is_empty() {
        return parsed.body.to_string();
    }
    format!("---\n{}\n---\n{}", inserted.join("\n"), parsed.body)
}

pub(crate) fn title(body: &str) -> Option<String> {
    body.lines()
        .find_map(|line| line.strip_prefix("# ").map(|t| t.trim().to_string()))
        .filter(|t| !t.is_empty())
        .or_else(|| {
            body.lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .map(|line| line.chars().take(60).collect())
        })
}

pub(crate) struct Section {
    pub heading: Vec<String>,
    pub text: String,
}

impl Section {
    pub fn prose(&self) -> String {
        prose(&self.text)
    }
}

pub(crate) fn prose(text: &str) -> String {
    text.lines()
        .filter(|line| heading_level(line).is_none())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Pieces of a section short enough for an embedding model, cut between
/// lines where a line fits.
pub(crate) fn passages(prose: &str) -> Vec<String> {
    const LENGTH: usize = 800;
    let mut found = Vec::new();
    let mut current = String::new();
    let mut length = 0;
    for line in prose.split_inclusive('\n') {
        let chars: Vec<char> = line.chars().collect();
        for piece in chars.chunks(LENGTH) {
            if length + piece.len() > LENGTH {
                found.push(std::mem::take(&mut current));
                length = 0;
            }
            current.extend(piece);
            length += piece.len();
        }
    }
    found.push(current);
    found.retain(|passage| !passage.trim().is_empty());
    found
}

/// The beginning of a passage nobody searched for by its words.
pub(crate) fn opening(passage: &str) -> String {
    const LENGTH: usize = 160;
    let squeezed = passage.split_whitespace().collect::<Vec<_>>().join(" ");
    match squeezed.char_indices().nth(LENGTH) {
        Some((end, _)) => format!("{}…", &squeezed[..end]),
        None => squeezed,
    }
}

fn heading_level(line: &str) -> Option<(usize, &str)> {
    let level = line.chars().take_while(|c| *c == '#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let rest = &line[level..];
    if !rest.is_empty() && !rest.starts_with(' ') {
        return None;
    }
    Some((level, rest.trim()))
}

pub(crate) fn sections(body: &str) -> Vec<Section> {
    let mut sections = Vec::new();
    let mut stack: Vec<(usize, String)> = Vec::new();
    let mut current = Section {
        heading: Vec::new(),
        text: String::new(),
    };
    let mut fenced = false;
    for line in body.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        if let Some((level, name)) = (!fenced).then(|| heading_level(line)).flatten() {
            if !current.text.trim().is_empty() {
                sections.push(current);
            }
            stack.retain(|(l, _)| *l < level);
            stack.push((level, name.to_string()));
            current = Section {
                heading: stack.iter().map(|(_, n)| n.clone()).collect(),
                text: String::new(),
            };
        }
        current.text.push_str(line);
        current.text.push('\n');
    }
    if !current.text.trim().is_empty() {
        sections.push(current);
    }
    sections
}

pub(crate) fn links(body: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = body;
    while let Some(start) = rest.find("](") {
        let after = &rest[start + 2..];
        let Some(end) = after.find(')') else { break };
        let raw = after[..end].trim();
        let raw = match raw.strip_prefix('<') {
            Some(inner) => inner.split('>').next().unwrap_or_default(),
            None => raw
                .find(" \"")
                .or_else(|| raw.find(" '"))
                .map_or(raw, |i| &raw[..i])
                .trim(),
        };
        let target = raw.split('#').next().unwrap_or_default();
        let external = target.contains("://") || target.starts_with("mailto:");
        if !target.is_empty() && !external && !found.iter().any(|f| f == target) {
            found.push(target.to_string());
        }
        rest = &after[end..];
    }
    found
}

/// The text outside fenced blocks and inline code.
fn without_code(body: &str) -> String {
    let mut out = String::new();
    let mut fence: Option<(char, usize)> = None;
    for line in body.lines() {
        // The character and length of a fence, and what follows it.
        let start = line.trim_start();
        let marker = ['`', '~'].into_iter().find_map(|c| {
            let after = start.trim_start_matches(c);
            let length = start.len() - after.len();
            (length >= 3).then_some((c, length, after))
        });
        match (fence, marker) {
            (None, Some((c, length, after))) if c == '~' || !after.contains('`') => {
                fence = Some((c, length));
            }
            (Some((open, least)), Some((c, length, after)))
                if c == open && length >= least && after.trim().is_empty() =>
            {
                fence = None;
            }
            (Some(_), _) => {}
            (None, _) => {
                let mut rest = line;
                while let Some(at) = rest.find('`') {
                    let run = rest[at..].chars().take_while(|c| *c == '`').count();
                    let after = &rest[at + run..];
                    let Some(end) = after.find(&rest[at..at + run]) else {
                        break;
                    };
                    out.push_str(&rest[..at]);
                    rest = &after[end + run..];
                }
                out.push_str(rest);
            }
        }
        out.push('\n');
    }
    out
}

/// The documents named by `[[name]]` links, without label and heading.
pub(crate) fn named_links(body: &str) -> Vec<String> {
    let prose = without_code(body);
    let mut found: Vec<String> = Vec::new();
    for line in prose.lines() {
        let mut rest = line;
        while let Some(start) = rest.find("[[") {
            let embedded = rest[..start].ends_with('!');
            let after = &rest[start + 2..];
            let Some(end) = after.find("]]") else { break };
            let name = after[..end].split(['|', '#']).next().unwrap_or_default();
            // Inside a table the separator before a label is escaped.
            let name = name.trim_end_matches('\\').trim();
            let attachment = embedded
                && Path::new(name)
                    .extension()
                    .is_some_and(|ext| !ext.eq_ignore_ascii_case("md"));
            if !name.is_empty() && !attachment && !found.iter().any(|f| f == name) {
                found.push(name.to_string());
            }
            rest = &after[end + 2..];
        }
    }
    found
}

/// What a `[[name]]` link and the path of its document have in common.
pub(crate) fn link_name(path: &str) -> String {
    let name = normalize(path.trim_start_matches('/'));
    name.strip_suffix(".md").map(str::to_string).unwrap_or(name)
}

pub(crate) fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(byte) = text
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn resolve_relative(from_dir: &Path, target: &str) -> Option<PathBuf> {
    let mut resolved = PathBuf::new();
    for component in from_dir.join(percent_decode(target)).components() {
        match component {
            Component::Normal(part) => resolved.push(part),
            Component::ParentDir => {
                if !resolved.pop() {
                    return None;
                }
            }
            Component::CurDir => {}
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(resolved)
}

pub(crate) fn file_name(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.').trim();
    let cleaned: String = cleaned.chars().take(100).collect();
    if cleaned.is_empty() {
        "Untitled".into()
    } else {
        cleaned
    }
}

pub(crate) fn is_date(value: &str) -> bool {
    let b = value.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
        && (1..=12).contains(&value[5..7].parse::<u32>().unwrap_or(0))
        && (1..=31).contains(&value[8..10].parse::<u32>().unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalization_folds_width_and_case() {
        assert_eq!(normalize("ＡＢＣ班 Lamp"), "abc班 lamp");
    }

    #[test]
    fn front_matter_is_split_from_the_body_with_its_line_offset() {
        let parsed = parse("---\na: 1\nb: 2\n---\n# T\n");
        assert_eq!(parsed.front, Some("a: 1\nb: 2\n"));
        assert_eq!(parsed.body, "# T\n");
    }

    #[test]
    fn text_without_a_closing_delimiter_has_no_front_matter() {
        assert!(parse("---\na: 1\n# T\n").front.is_none());
    }

    #[test]
    fn setting_fields_keeps_other_lines_and_puts_new_ones_first() {
        let text = with_fields(
            "---\nauthor: Mina\n---\nBody\n",
            &[("akasha-id", Some("x"))],
        );
        assert_eq!(text, "---\nakasha-id: x\nauthor: Mina\n---\nBody\n");
        let replaced = with_fields(&text, &[("akasha-id", Some("y"))]);
        assert_eq!(replaced, "---\nakasha-id: y\nauthor: Mina\n---\nBody\n");
    }

    #[test]
    fn removing_the_last_field_drops_the_front_matter() {
        assert_eq!(
            with_fields("---\na: 1\n---\nBody\n", &[("a", None)]),
            "Body\n"
        );
    }

    #[test]
    fn blocks_keep_continuation_lines_with_their_key() {
        assert_eq!(
            blocks(Some("a: 1\ntags:\n  - x\nb: two words\n")),
            vec![
                ("a".to_string(), "a: 1".to_string()),
                ("tags".to_string(), "tags:\n  - x".to_string()),
                ("b".to_string(), "b: two words".to_string()),
            ]
        );
    }

    #[test]
    fn replacing_a_field_replaces_its_continuation_lines_too() {
        let text = with_fields(
            "---\ntags:\n  - x\nb: 1\n---\nBody\n",
            &[("tags", Some("[y]"))],
        );
        assert_eq!(text, "---\ntags: [y]\nb: 1\n---\nBody\n");
    }

    #[test]
    fn list_fields_accept_brackets_and_quotes() {
        assert_eq!(
            list_field(Some("tags: [frost, \"night sky\"]\n"), "tags"),
            vec!["frost", "night sky"]
        );
    }

    #[test]
    fn sections_follow_the_heading_path_and_skip_fenced_code() {
        let found = sections("# A\nintro\n## B\nx\n```\n# not\n```\n### C\ny\n## D\nz\n");
        let headings: Vec<_> = found.iter().map(|s| s.heading.join("/")).collect();
        assert_eq!(headings, vec!["A", "A/B", "A/B/C", "A/D"]);
        assert!(found[1].text.contains("# not"));
    }

    #[test]
    fn passages_cut_between_lines_and_lose_nothing() {
        let prose = format!(
            "{}\n{}\n\n{}\n",
            "あ".repeat(500),
            "b".repeat(400),
            "c".repeat(2000)
        );
        let found = passages(&prose);
        assert_eq!(found.concat(), prose);
        assert!(found.iter().all(|p| p.chars().count() <= 800));
        assert_eq!(found[0], format!("{}\n", "あ".repeat(500)));
        assert!(passages(" \n\n").is_empty());
    }

    #[test]
    fn links_skip_external_targets_and_fragments() {
        let found = links(
            "[a](x.md#part) ![b](img.png) [c](https://e.com) [d](<y z.md> \"t\") [e](x.md) [f](a b.md \"t\")",
        );
        assert_eq!(found, vec!["x.md", "img.png", "y z.md", "a b.md"]);
    }

    #[test]
    fn named_links_drop_labels_headings_code_and_embedded_attachments() {
        let found = named_links(
            "[[a]] [[b#Part|label]] [[c\\|label]] ![[photo.png]] ![[d]] [[#Here]]\n`[[e]]` ``x ` [[f]]`` [[v1.2 plan]]\n~~~\n[[g]]\n~~~\n[[open",
        );
        assert_eq!(found, vec!["a", "b", "c", "d", "v1.2 plan"]);
    }

    #[test]
    fn link_names_ignore_case_width_composition_and_the_extension() {
        assert_eq!(link_name("Guides/ＡＢ ガイド.md"), "guides/ab ガイド");
        assert_eq!(link_name("カ\u{3099}イド"), link_name("ガイド.MD"));
    }

    #[test]
    fn relative_targets_resolve_and_cannot_escape_the_root() {
        assert_eq!(
            resolve_relative(Path::new("Lists"), "../Topics/Star%20Club/A.md"),
            Some(PathBuf::from("Topics/Star Club/A.md"))
        );
        assert_eq!(resolve_relative(Path::new(""), "../x.md"), None);
    }

    #[test]
    fn excerpts_quote_the_original_text_around_the_match() {
        let text = "ＡＢＣ班は先に着く。";
        assert_eq!(excerpt(text, &["abc班".into()]), "ＡＢＣ班は先に着く。");
    }

    #[test]
    fn file_names_drop_path_separators() {
        assert_eq!(file_name("a/b: c?"), "a-b- c-");
        assert_eq!(file_name("  "), "Untitled");
    }

    #[test]
    fn dates_must_be_calendar_like() {
        assert!(is_date("2026-12-12"));
        assert!(!is_date("2026-13-01"));
        assert!(!is_date("12/12"));
    }
}
