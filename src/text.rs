use pulldown_cmark::{Event, LinkType, Parser, Tag};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::ops::Range;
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

/// The distinct runs of three characters, each packed into one number,
/// because a lookup compares those of the whole collection.
fn trigrams(text: &str) -> Vec<u64> {
    let squeezed = normalize(text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let chars: Vec<u64> = squeezed.chars().map(|c| u64::from(u32::from(c))).collect();
    let mut grams: Vec<u64> = chars
        .windows(3)
        .map(|w| w[0] << 42 | w[1] << 21 | w[2])
        .collect();
    grams.sort_unstable();
    grams.dedup();
    grams
}

/// Source texts to compare others with, looked up by what they contain so
/// that another text is read once however many sources there are.
pub(crate) struct Wording {
    sizes: Vec<usize>,
    holders: HashMap<u64, Vec<usize>>,
}

impl Wording {
    pub fn of(sources: &[String]) -> Self {
        let mut sizes = Vec::new();
        let mut holders: HashMap<u64, Vec<usize>> = HashMap::new();
        for (i, source) in sources.iter().enumerate() {
            let grams = trigrams(source);
            sizes.push(grams.len());
            for gram in grams {
                holders.entry(gram).or_default().push(i);
            }
        }
        Self { sizes, holders }
    }

    /// How much wording the text shares with the source most like it, as
    /// the Dice coefficient of their runs of three characters.
    pub fn shared_with(&self, text: &str) -> f64 {
        let grams = trigrams(text);
        let mut shared = vec![0_u32; self.sizes.len()];
        for holders in grams.iter().filter_map(|gram| self.holders.get(gram)) {
            for &source in holders {
                shared[source] += 1;
            }
        }
        shared
            .iter()
            .zip(&self.sizes)
            .filter(|(shared, _)| **shared > 0)
            .map(|(shared, size)| 2.0 * f64::from(*shared) / (size + grams.len()) as f64)
            .fold(0.0, f64::max)
    }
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

/// Where the targets of relative links are, without their fragments.
fn link_places(body: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = body[from..].find("](").map(|i| from + i + 2) {
        let Some(end) = body[start..].find(')').map(|i| start + i) else {
            break;
        };
        from = end;
        let raw = body[start..end].trim_start();
        let (start, raw) = match raw.strip_prefix('<') {
            Some(inner) => (
                end - inner.len(),
                inner.split('>').next().unwrap_or_default(),
            ),
            None => (
                end - raw.len(),
                raw.find(" \"")
                    .or_else(|| raw.find(" '"))
                    .map_or(raw, |i| &raw[..i])
                    .trim_end(),
            ),
        };
        let target = raw.split('#').next().unwrap_or_default();
        let external = target.contains("://") || target.starts_with("mailto:");
        if !target.is_empty() && !external {
            found.push(start..start + target.len());
        }
    }
    found
}

fn distinct(body: &str, places: Vec<Range<usize>>) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for place in places {
        if !found.iter().any(|f| *f == body[place.clone()]) {
            found.push(body[place].to_string());
        }
    }
    found
}

pub(crate) fn links(body: &str) -> Vec<String> {
    distinct(body, link_places(body))
}

/// The text with some parts blanked out, so that every other character
/// stays at its place.
fn without(body: &str, unwanted: impl Fn(&Event<'_>) -> bool) -> String {
    let mut out = String::with_capacity(body.len());
    let mut kept = 0;
    for (event, range) in Parser::new(body).into_offset_iter() {
        if range.start >= kept && unwanted(&event) {
            out.push_str(&body[kept..range.start]);
            out.extend(body[range.clone()].bytes().map(|b| match b {
                b'\r' | b'\n' => b as char,
                _ => ' ',
            }));
            kept = range.end;
        }
    }
    out.push_str(&body[kept..]);
    out
}

fn is_code(event: &Event<'_>) -> bool {
    matches!(event, Event::Code(_) | Event::Start(Tag::CodeBlock(_)))
}

fn without_code(body: &str) -> String {
    without(body, is_code)
}

/// Where a Markdown reader sees the targets of relative links, for writing
/// there. Text that only looks like a link is left out.
pub(crate) fn editable_links(body: &str) -> Vec<Range<usize>> {
    let places = link_places(body);
    let mut found = Vec::new();
    for (event, range) in Parser::new(body).into_offset_iter() {
        let Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) = event else {
            continue;
        };
        let target = dest_url.split('#').next().unwrap_or_default();
        // The target comes last, after any image the label holds.
        let last = places
            .iter()
            .rev()
            .find(|at| range.start <= at.start && at.end <= range.end);
        if let Some(at) = last
            && body[at.clone()] == *target
        {
            found.push(at.clone());
        }
    }
    found
}

/// Where the names in `[[name]]` links are, for writing there.
pub(crate) fn editable_names(body: &str) -> Vec<Range<usize>> {
    let prose = without(body, |event| {
        is_code(event) || matches!(event, Event::InlineHtml(_) | Event::Start(Tag::HtmlBlock))
    });
    let mut found = named_link_places(&prose);
    for (event, range) in Parser::new(body).into_offset_iter() {
        if let Event::Start(Tag::Link { link_type, .. } | Tag::Image { link_type, .. }) = event
            && matches!(link_type, LinkType::Inline | LinkType::Autolink)
        {
            found.retain(|at| at.end <= range.start || range.end <= at.start);
        }
    }
    found.retain(|at| !prose[..at.start].trim_end().ends_with("\\[["));
    found
}

/// Where the text after the front matter begins. Other programs also write
/// front matter with Windows line ends, which `parse` leaves in the body.
pub(crate) fn body_start(content: &str) -> usize {
    if !content.starts_with("---\r\n") {
        return content.len() - parse(content).body.len();
    }
    let mut end = 0;
    for (i, line) in content.split_inclusive('\n').enumerate() {
        end += line.len();
        if i > 0 && line.trim_end_matches(['\n', '\r']) == "---" {
            return end;
        }
    }
    0
}

/// Where the names in `[[name]]` links are, without label and heading.
fn named_link_places(prose: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut line_start = 0;
    for line in prose.split_inclusive('\n') {
        let mut from = 0;
        while let Some(start) = line[from..].find("[[").map(|i| from + i) {
            let embedded = line[from..start].ends_with('!');
            let Some(end) = line[start + 2..].find("]]").map(|i| start + 2 + i) else {
                break;
            };
            let inner = &line[start + 2..end];
            let name = inner.split(['|', '#']).next().unwrap_or_default();
            // Inside a table the separator before a label is escaped.
            let name = name.trim_end_matches('\\').trim_end();
            let at = line_start + start + 2 + (name.len() - name.trim_start().len());
            let name = name.trim_start();
            let attachment = embedded
                && Path::new(name)
                    .extension()
                    .is_some_and(|ext| !ext.eq_ignore_ascii_case("md"));
            if !name.is_empty() && !attachment {
                found.push(at..at + name.len());
            }
            from = end + 2;
        }
        line_start += line.len();
    }
    found
}

/// The documents named by `[[name]]` links, without label and heading.
pub(crate) fn named_links(body: &str) -> Vec<String> {
    let prose = without_code(body);
    distinct(&prose, named_link_places(&prose))
}

/// The target of a Markdown link from a document in `folder` to `path`,
/// both in the archive. Letters of any script stay readable.
pub(crate) fn relative_link(folder: &str, path: &str) -> String {
    let from: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    let to: Vec<&str> = path.split('/').collect();
    let shared = from
        .iter()
        .zip(&to[..to.len() - 1])
        .take_while(|(a, b)| a == b)
        .count();
    let mut out = "../".repeat(from.len() - shared);
    for c in to[shared..].join("/").chars() {
        if c.is_whitespace() || c.is_control() || "%()<>#?:\\\"".contains(c) {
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

/// A name for what is kept about a document with this identity.
pub(crate) fn identity_name(id: &str) -> String {
    let generated = (25..=32).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    if generated {
        id.to_string()
    } else {
        // An identity written by hand can hold anything, even a path.
        sha256_hex(id.as_bytes())
    }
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
    fn relative_links_keep_letters_and_encode_what_would_end_the_link() {
        assert_eq!(
            relative_link("Browse/Topics", "Topics/星の会/a (b) 50%.md"),
            "../../Topics/星の会/a%20%28b%29%2050%25.md"
        );
        assert_eq!(relative_link("A/B", "A/c.md"), "../c.md");
        assert_eq!(relative_link("A", "A/B/c.md"), "B/c.md");
        assert_eq!(relative_link("", "c.md"), "c.md");
    }

    #[test]
    fn only_what_a_markdown_reader_shows_as_a_link_is_editable() {
        let body = "[a](a.md) ![b](<b.md> \"t\") [![c](c.png)](d.md#x) \\[e](e.md) `[f](f.md)`\n\n\
            <!-- [g](g.md) [[h]] -->\n\n    [i](i.md)\n\n[[j|k]] \\[[l]] [m](https://example.test/[[n]]) [[o]]\n\n[o]: p.md\n";
        let at = |places: Vec<Range<usize>>| {
            let mut found: Vec<&str> = places.into_iter().map(|at| &body[at]).collect();
            found.sort_unstable();
            found
        };
        assert_eq!(
            at(editable_links(body)),
            vec!["a.md", "b.md", "c.png", "d.md"]
        );
        assert_eq!(at(editable_names(body)), vec!["j", "o"]);
    }

    #[test]
    fn the_body_starts_after_front_matter_with_any_line_ends() {
        for (front, body) in [
            ("---\na: b\n---\n", "text"),
            ("---\r\na: b\r\n---\r\n", "text"),
            ("---\r\na: b\r\n---", ""),
            ("", "---\r\nopen"),
        ] {
            assert_eq!(body_start(&format!("{front}{body}")), front.len());
        }
    }

    #[test]
    fn code_is_blanked_without_moving_the_rest() {
        let text = "a `コード` b\r\n```\r\nc\r\n```\r\nd\n";
        let blanked = without_code(text);
        assert_eq!(blanked.len(), text.len());
        assert_eq!(blanked.find('b'), text.find('b'));
        assert_eq!(blanked.find('d'), text.rfind('d'));
        assert!(!blanked.contains('c'));
        let indented = without_code("- a\n\n    b\n\nc\n\n    d\n");
        assert!(indented.contains('b'));
        assert!(!indented.contains('d'));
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
