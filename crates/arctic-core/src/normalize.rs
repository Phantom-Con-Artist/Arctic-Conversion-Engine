use serde_json::{Map, Value};

use crate::ir::LineEndingPolicy;

/// Strip an optional UTF-8 BOM and normalize line endings to `\n`.
/// Returns `(normalized_text, had_crlf)`.
pub fn normalize_input(input: &str) -> (String, bool) {
    let stripped = input.strip_prefix('\u{feff}').unwrap_or(input);
    let had_crlf = stripped.contains("\r\n");
    if !had_crlf && !stripped.contains('\r') {
        return (stripped.to_string(), false);
    }
    let normalized = stripped.replace("\r\n", "\n").replace('\r', "\n");
    (normalized, had_crlf)
}

/// Apply the requested line ending policy to LF-normalized text.
pub fn apply_line_endings(text: &str, policy: LineEndingPolicy, input_had_crlf: bool) -> String {
    let use_crlf = match policy {
        LineEndingPolicy::Lf => false,
        LineEndingPolicy::Crlf => true,
        LineEndingPolicy::Auto => input_had_crlf,
    };
    if use_crlf {
        text.replace('\n', "\r\n")
    } else {
        text.to_string()
    }
}

/// Split an LF-normalized cell source string into the Jupyter `source: Vec<String>` format,
/// where each line except possibly the last ends with `\n`.
pub fn source_to_lines(source: &str) -> Vec<String> {
    if source.is_empty() {
        return Vec::new();
    }
    source.split_inclusive('\n').map(str::to_string).collect()
}

/// Join a Jupyter `source: &[String]` slice into a single LF-normalized string.
pub fn lines_to_source(lines: &[String]) -> String {
    let joined = lines.concat();
    let (normalized, _) = normalize_input(&joined);
    normalized
}

/// Keys in one fixed order, all the way down: the same notebook must give the same bytes.
pub fn sort_keys(map: &Map<String, Value>) -> Map<String, Value> {
    let mut entries: Vec<_> = map.iter().collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));
    entries.into_iter().map(|(k, v)| (k.clone(), sort_value(v))).collect()
}

fn sort_value(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(sort_keys(map)),
        Value::Array(items) => Value::Array(items.iter().map(sort_value).collect()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_bom_and_normalizes_crlf() {
        let (out, had_crlf) = normalize_input("\u{feff}a = 1\r\nb = 2\r\n");
        assert!(had_crlf);
        assert_eq!(out, "a = 1\nb = 2\n");
    }

    #[test]
    fn source_lines_round_trip() {
        let src = "x = 1\ny = 2\nprint(x + y)";
        let lines = source_to_lines(src);
        assert_eq!(lines, vec!["x = 1\n", "y = 2\n", "print(x + y)"]);
        assert_eq!(lines_to_source(&lines), src);
    }
}
