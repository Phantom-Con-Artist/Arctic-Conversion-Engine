use serde_json::{Map, Value};

use crate::ir::{Diagnostic, Severity};

/// Result of extracting an optional `# --- ... # ---` YAML frontmatter block from the top of a `.py` file.
#[derive(Debug, Default)]
pub struct ExtractedFrontmatter {
    /// Leading lines preserved before frontmatter (e.g. shebang, encoding comment) if needed.
    pub metadata: Map<String, Value>,
    /// Number of lines consumed from the top of the file.
    pub consumed_lines: usize,
    pub diagnostics: Vec<Diagnostic>,
}

/// Extract optional YAML frontmatter (`# ---` ... `# ---`) from the start of LF-normalized lines.
/// Allows optional shebang (`#!...`) or PEP 263 encoding comment before the frontmatter.
pub fn parse_frontmatter(lines: &[&str]) -> ExtractedFrontmatter {
    let mut result = ExtractedFrontmatter::default();
    let mut idx = 0;

    // Skip optional shebang and encoding comment lines before frontmatter.
    while idx < lines.len() && idx < 2 {
        let line = lines[idx];
        if (idx == 0 && line.starts_with("#!"))
            || (line.starts_with('#') && line.contains("coding"))
        {
            idx += 1;
        } else {
            break;
        }
    }

    if idx >= lines.len() || lines[idx].trim() != "# ---" {
        return result;
    }

    let start = idx + 1;
    let mut end = None;
    for (offset, line) in lines[start..].iter().enumerate() {
        if line.trim() == "# ---" {
            end = Some(start + offset);
            break;
        }
        // Frontmatter lines must be comments.
        if !line.starts_with('#') {
            return result;
        }
    }

    let Some(end_idx) = end else {
        return result;
    };

    let mut yaml_body = String::new();
    for line in &lines[start..end_idx] {
        let stripped = line
            .strip_prefix("# ")
            .or_else(|| line.strip_prefix('#'))
            .unwrap_or(line);
        yaml_body.push_str(stripped);
        yaml_body.push('\n');
    }

    match serde_yaml_ng::from_str::<Value>(&yaml_body) {
        Ok(Value::Object(root)) => {
            if let Some(Value::Object(jupyter_meta)) = root.get("jupyter") {
                result.metadata = jupyter_meta.clone();
            } else {
                result.metadata = root;
            }
        }
        Ok(_) => {
            result.diagnostics.push(Diagnostic {
                severity: Severity::Warning,
                code: "INVALID_FRONTMATTER".to_string(),
                message: "YAML frontmatter did not decode to a mapping object; ignoring.".to_string(),
                line: Some(start + 1),
                cell_index: None,
            });
        }
        Err(err) => {
            result.diagnostics.push(Diagnostic {
                severity: Severity::Warning,
                code: "MALFORMED_FRONTMATTER".to_string(),
                message: format!("Failed to parse YAML frontmatter: {err}"),
                line: Some(start + 1),
                cell_index: None,
            });
        }
    }

    // Consume the closing `# ---` plus any immediate blank line after it.
    let mut consumed = end_idx + 1;
    while consumed < lines.len() && lines[consumed].trim().is_empty() {
        consumed += 1;
    }
    result.consumed_lines = consumed;
    result
}

/// Emit a Jupytext-compatible `# ---` YAML frontmatter block for notebook-level metadata.
pub fn emit_frontmatter(metadata: &Map<String, Value>) -> Option<String> {
    if metadata.is_empty() {
        return None;
    }

    let mut wrapper = Map::new();
    wrapper.insert("jupyter".to_string(), Value::Object(metadata.clone()));
    let yaml = serde_yaml_ng::to_string(&Value::Object(wrapper)).ok()?;

    let mut out = String::from("# ---\n");
    for line in yaml.lines() {
        if line == "---" {
            continue;
        }
        if line.is_empty() {
            out.push_str("#\n");
        } else {
            out.push_str("# ");
            out.push_str(line);
            out.push('\n');
        }
    }
    out.push_str("# ---\n");
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn frontmatter_round_trip() {
        let mut meta = Map::new();
        meta.insert(
            "kernelspec".to_string(),
            json!({
                "display_name": "Python 3",
                "language": "python",
                "name": "python3"
            }),
        );

        let emitted = emit_frontmatter(&meta).expect("should emit frontmatter");
        let lines: Vec<&str> = emitted.lines().collect();
        let parsed = parse_frontmatter(&lines);
        assert!(parsed.diagnostics.is_empty());
        assert_eq!(parsed.metadata, meta);
    }
}
