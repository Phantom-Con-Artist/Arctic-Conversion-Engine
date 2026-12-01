use serde_json::{Map, Value};

use crate::ir::{CellType, Diagnostic, MetadataPolicy, Severity};

/// Colab keeps an `id` of its own in the metadata; in a header, `id` is the cell's.
const METADATA_ID: &str = "metadata.id";
const ATTACHMENTS: &str = "arctic_attachments";

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedHeader {
    pub cell_type: CellType,
    pub id: Option<String>,
    pub metadata: Map<String, Value>,
    pub attachments: Option<Map<String, Value>>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Parse a `# %% ...` cell delimiter line.
///
/// Supports:
/// - `# %%` / `#%%` (code)
/// - `# %% [markdown]` / `# %% [raw]` / `# %% [code]`
/// - Trailing JSON object: `# %% {"id": "c1", "tags": ["parameters"]}`
/// - Jupytext-style `key=value` tokens: `# %% id="c1" tags=["parameters"]`
/// - Optional human title before JSON metadata (ignored or stored if desired)
pub fn parse_cell_header(line: &str, line_number: usize, cell_index: usize) -> ParsedHeader {
    let mut diagnostics = Vec::new();

    let after_hash = line.strip_prefix('#').unwrap_or(line).trim_start();
    let rest = after_hash
        .strip_prefix("%%")
        .unwrap_or(after_hash)
        .trim_start();

    // 1. Optional [cell_type]
    let (cell_type, rest) = if let Some(after_open) = rest.strip_prefix('[') {
        if let Some(close_idx) = after_open.find(']') {
            let tag = after_open[..close_idx].trim().to_ascii_lowercase();
            let ct = match tag.as_str() {
                "markdown" | "md" => CellType::Markdown,
                "raw" => CellType::Raw,
                "code" => CellType::Code,
                other => {
                    diagnostics.push(Diagnostic {
                        severity: Severity::Warning,
                        code: "UNKNOWN_CELL_TYPE".to_string(),
                        message: format!("Unknown cell type '[{other}]'; defaulting to code cell."),
                        line: Some(line_number),
                        cell_index: Some(cell_index),
                    });
                    CellType::Code
                }
            };
            (ct, after_open[close_idx + 1..].trim_start())
        } else {
            (CellType::Code, rest)
        }
    } else {
        (CellType::Code, rest)
    };

    let mut metadata = Map::new();

    // 2. Trailing JSON object `{...}` if present (scan from the right so `{braces}` in titles don't break it).
    if let Some(json_start) = find_trailing_json_object_start(rest) {
        let json_slice = rest[json_start..].trim();
        match serde_json::from_str::<Value>(json_slice) {
            Ok(Value::Object(map)) => {
                metadata = map;
            }
            Ok(_) => {
                diagnostics.push(Diagnostic {
                    severity: Severity::Warning,
                    code: "MALFORMED_CELL_META".to_string(),
                    message: "Cell header JSON must be an object; ignoring metadata.".to_string(),
                    line: Some(line_number),
                    cell_index: Some(cell_index),
                });
            }
            Err(err) => {
                diagnostics.push(Diagnostic {
                    severity: Severity::Warning,
                    code: "MALFORMED_CELL_META".to_string(),
                    message: format!("Failed to parse cell header JSON: {err}"),
                    line: Some(line_number),
                    cell_index: Some(cell_index),
                });
            }
        }
    } else if !rest.is_empty() && rest.contains('=') {
        // 3. Jupytext-style `key=value` fallback (e.g., `id="abc" tags=["foo"]`)
        parse_kv_attributes(rest, &mut metadata);
    }

    let id = metadata
        .remove("id")
        .and_then(|v| v.as_str().map(str::to_string));
    if let Some(own) = metadata.remove(METADATA_ID) {
        metadata.insert("id".to_string(), own);
    }
    let is_bundle = |v: &Value| v.as_object().is_some_and(|m| !m.is_empty() && m.values().all(Value::is_object));
    let attachments = match metadata.get(ATTACHMENTS) {
        Some(v) if is_bundle(v) => metadata.remove(ATTACHMENTS).and_then(|v| match v {
            Value::Object(map) => Some(map),
            _ => None,
        }),
        _ => None,
    };

    ParsedHeader {
        cell_type,
        id,
        metadata,
        attachments,
        diagnostics,
    }
}

/// Find the byte index of a trailing JSON object `{...}` on a header line.
/// If the line ends with `}`, walks backwards to find the matching `{` (respecting JSON strings),
/// so titles like `Plot {x} vs {y} {"id": "c1"}` parse cleanly.
/// If the line has an unclosed `{` (malformed JSON), falls back to the last `{` so a warning is emitted.
fn find_trailing_json_object_start(rest: &str) -> Option<usize> {
    let trimmed = rest.trim_end();
    if trimmed.ends_with('}') {
        let bytes = trimmed.as_bytes();
        let mut depth = 0usize;
        let mut in_string = false;
        let mut i = bytes.len();
        while i > 0 {
            i -= 1;
            let b = bytes[i];
            if b == b'"' {
                // Count preceding backslashes to check if quote is escaped.
                let mut bs = 0usize;
                let mut j = i;
                while j > 0 && bytes[j - 1] == b'\\' {
                    bs += 1;
                    j -= 1;
                }
                if bs % 2 == 0 {
                    in_string = !in_string;
                }
            } else if !in_string {
                if b == b'}' {
                    depth += 1;
                } else if b == b'{' {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(i);
                    }
                }
            }
        }
    }
    trimmed.rfind('{')
}

/// Lightweight parser for Jupytext-style `key=json_value` pairs on a `# %%` header line.
fn parse_kv_attributes(input: &str, out: &mut Map<String, Value>) {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let key_start = i;
        while i < len
            && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'-')
        {
            i += 1;
        }
        if i >= len || bytes[i] != b'=' || i == key_start {
            // Skip token that isn't `key=val` (e.g., a plain title word).
            while i < len && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            continue;
        }
        let key = &input[key_start..i];
        i += 1; // skip '='
        if i >= len {
            break;
        }

        let val_start = i;
        match bytes[i] {
            b'"' => {
                i += 1;
                while i < len {
                    if bytes[i] == b'\\' {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == b'"' {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
            }
            b'[' => {
                let mut depth = 0usize;
                let mut in_str = false;
                while i < len {
                    match bytes[i] {
                        b'\\' if in_str => {
                            i += 2;
                            continue;
                        }
                        b'"' => in_str = !in_str,
                        b'[' if !in_str => depth += 1,
                        b']' if !in_str => {
                            depth = depth.saturating_sub(1);
                            if depth == 0 {
                                i += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
            }
            _ => {
                while i < len && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
            }
        }

        let raw_val = &input[val_start..i];
        if let Ok(parsed) = serde_json::from_str::<Value>(raw_val) {
            out.insert(key.to_string(), parsed);
        } else {
            out.insert(key.to_string(), Value::String(raw_val.to_string()));
        }
    }
}

/// Emit a canonical `# %%` cell header line according to the configured `MetadataPolicy`.
pub fn emit_cell_header(
    cell_type: CellType,
    id: &str,
    metadata: &Map<String, Value>,
    attachments: Option<&Map<String, Value>>,
    policy: MetadataPolicy,
) -> String {
    let mut header = match cell_type {
        CellType::Code => "# %%".to_string(),
        CellType::Markdown => "# %% [markdown]".to_string(),
        CellType::Raw => "# %% [raw]".to_string(),
    };

    if policy == MetadataPolicy::None {
        return header;
    }

    let mut out_meta = Map::new();
    if !id.is_empty() {
        out_meta.insert("id".to_string(), Value::String(id.to_string()));
    }

    match policy {
        MetadataPolicy::All => {
            for (k, v) in metadata {
                let key = if k == "id" { METADATA_ID } else { k };
                out_meta.insert(key.to_string(), v.clone());
            }
        }
        MetadataPolicy::Minimal => {
            for key in ["tags", "name"] {
                if let Some(v) = metadata.get(key) {
                    out_meta.insert(key.to_string(), v.clone());
                }
            }
        }
        MetadataPolicy::None => unreachable!(),
    }

    if let Some(map) = attachments {
        out_meta.insert(ATTACHMENTS.to_string(), Value::Object(map.clone()));
    }

    if !out_meta.is_empty() {
        if let Ok(json) = serde_json::to_string(&Value::Object(out_meta)) {
            header.push(' ');
            header.push_str(&json);
        }
    }

    header
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_json_and_jupytext_kv_headers() {
        let h1 = parse_cell_header(r#"# %% [markdown] {"id": "m1", "tags": ["intro"]}"#, 1, 0);
        assert_eq!(h1.cell_type, CellType::Markdown);
        assert_eq!(h1.id.as_deref(), Some("m1"));
        assert_eq!(h1.metadata.get("tags"), Some(&json!(["intro"])));
        assert!(h1.diagnostics.is_empty());

        let h2 = parse_cell_header(r#"# %% id="c2" tags=["parameters"]"#, 5, 1);
        assert_eq!(h2.cell_type, CellType::Code);
        assert_eq!(h2.id.as_deref(), Some("c2"));
        assert_eq!(h2.metadata.get("tags"), Some(&json!(["parameters"])));
    }

    #[test]
    fn warns_on_malformed_json_metadata() {
        let h = parse_cell_header("# %% {bad json", 3, 0);
        assert_eq!(h.cell_type, CellType::Code);
        assert!(h.diagnostics.iter().any(|d| d.code == "MALFORMED_CELL_META"));
    }
}
