//! Where a text occurs, and how it is cut out, without keeping the text.

use serde_json::Value;

pub(crate) fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

/// Whether a JSON object or list holds the text in one of its strings, also
/// where it had to be escaped there. The names of its fields are not text.
/// Anything else is taken as it is.
pub(crate) fn json_holds(json: &str, text: &str) -> bool {
    match serde_json::from_str::<Value>(json) {
        Ok(value @ (Value::Object(_) | Value::Array(_))) => value_holds(&value, text),
        _ => contains(json.as_bytes(), text.as_bytes()),
    }
}

fn value_holds(value: &Value, text: &str) -> bool {
    match value {
        Value::String(s) => contains(s.as_bytes(), text.as_bytes()),
        Value::Array(items) => items.iter().any(|item| value_holds(item, text)),
        Value::Object(fields) => fields.values().any(|item| value_holds(item, text)),
        _ => false,
    }
}

/// The byte ranges, as start and length, whose removal leaves no occurrence
/// of `needle` in `bytes`. Removing one occurrence can join two pieces into
/// another, which is removed as well.
pub(crate) fn cuts(bytes: &[u8], needle: &[u8]) -> Vec<(usize, usize)> {
    if needle.is_empty() {
        return Vec::new();
    }
    let mut kept: Vec<usize> = (0..bytes.len()).collect();
    let mut from = 0;
    loop {
        let found = kept[from.min(kept.len())..]
            .windows(needle.len())
            .position(|w| w.iter().map(|&i| bytes[i]).eq(needle.iter().copied()));
        let Some(at) = found.map(|at| at + from) else {
            break;
        };
        kept.drain(at..at + needle.len());
        from = at.saturating_sub(needle.len() - 1);
    }
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    let mut kept = kept.into_iter().peekable();
    let mut next = 0;
    while next < bytes.len() {
        if kept.peek() == Some(&next) {
            kept.next();
        } else {
            match ranges.last_mut() {
                Some((start, len)) if *start + *len == next => *len += 1,
                _ => ranges.push((next, 1)),
            }
        }
        next += 1;
    }
    ranges
}

pub(crate) fn format_cuts(cuts: &[(usize, usize)]) -> String {
    let parts: Vec<String> = cuts.iter().map(|(s, n)| format!("{s}+{n}")).collect();
    parts.join(",")
}

/// None unless the ranges are in order, apart and inside `bytes`, as
/// `cuts` gives them.
pub(crate) fn cut(bytes: &[u8], cuts: &str) -> Option<Vec<u8>> {
    let mut kept = Vec::with_capacity(bytes.len());
    let mut at = 0;
    for part in cuts.split(',') {
        let (start, len) = part.split_once('+')?;
        let (start, len): (usize, usize) = (start.parse().ok()?, len.parse().ok()?);
        let end = start.checked_add(len)?;
        if len == 0 || start < at || end > bytes.len() {
            return None;
        }
        kept.extend_from_slice(&bytes[at..start]);
        at = end;
    }
    kept.extend_from_slice(&bytes[at..]);
    Some(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn erased(text: &str, needle: &str) -> String {
        let cuts = cuts(text.as_bytes(), needle.as_bytes());
        String::from_utf8(cut(text.as_bytes(), &format_cuts(&cuts)).unwrap()).unwrap()
    }

    #[test]
    fn every_occurrence_is_cut_and_the_rest_stays() {
        assert_eq!(erased("a SECRET b SECRET c", "SECRET"), "a  b  c");
        assert_eq!(erased("SECRETSECRET", "SECRET"), "");
        assert_eq!(erased("パスワードは秘密です", "秘密"), "パスワードはです");
    }

    #[test]
    fn a_text_that_a_cut_brings_together_is_cut_as_well() {
        assert_eq!(erased("xab-ab-cdcd-y", "ab-cd"), "x-y");
        assert_eq!(erased("aabb", "ab"), "");
    }

    #[test]
    fn neighbouring_cuts_become_one_range() {
        assert_eq!(
            format_cuts(&cuts(b"..abab..ab", b"ab")),
            "2+4,8+2".to_string()
        );
    }

    #[test]
    fn ranges_that_do_not_fit_the_bytes_cut_nothing() {
        for cuts in ["", "1", "0+0", "3+9", "4+1,2+1", "x+1", "1+1,1+1"] {
            assert_eq!(cut(b"abcdef", cuts), None, "{cuts}");
        }
    }

    #[test]
    fn a_text_escaped_in_json_is_found() {
        let json = serde_json::json!({ "text": "line \"one\"\nline two" }).to_string();
        assert!(json_holds(&json, "\"one\"\nline"));
        assert!(!json_holds(&json, "three"));
        assert!(!json_holds(&json, "text"));
        assert!(json_holds("# Plain text", "text"));
    }
}
