/// Comment a block of lines that is not Python: Markdown, raw text, and cell magics.
///
/// Emit rule:
/// - Empty line `""` -> `"#"`
/// - Non-empty line `s` -> `"# {s}"`
/// - A line that would then read as a `# %%` marker (`%% note` in Mermaid or LaTeX) gets a
///   backslash first, and one that has backslashes there gets one more: `"# \\%% note"`
///
/// Parse rule: the reverse. Lines without `#` are kept (tolerant for hand-edited files).
pub fn comment_line(line: &str) -> String {
    if line.is_empty() {
        "#".to_string()
    } else if is_marker_text(line) {
        format!("# \\{line}")
    } else {
        format!("# {line}")
    }
}

pub fn uncomment_line(line: &str) -> &str {
    let Some(rest) = line.strip_prefix("# ").or_else(|| line.strip_prefix('#')) else {
        return line;
    };
    match rest.strip_prefix('\\') {
        Some(inner) if is_marker_text(inner) => inner,
        _ => rest,
    }
}

/// Any number of backslashes, then what makes a comment a marker.
fn is_marker_text(line: &str) -> bool {
    let rest = line.trim_start_matches('\\').trim_start_matches([' ', '\t']);
    rest.strip_prefix("%%")
        .is_some_and(|after| matches!(after.as_bytes().first(), None | Some(b' ') | Some(b'\t') | Some(b'[')))
}

pub fn comment_markdown_source(source: &str) -> String {
    if source.is_empty() {
        return String::new();
    }
    source.split('\n').map(comment_line).collect::<Vec<_>>().join("\n")
}

pub fn uncomment_markdown_lines(lines: &[&str]) -> String {
    lines.iter().map(|line| uncomment_line(line)).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_commenting_is_strictly_bijective() {
        let md = "# Title\n\nSome text with **bold**\n## Subheading\n- item 1";
        let commented = comment_markdown_source(md);
        assert_eq!(
            commented,
            "# # Title\n#\n# Some text with **bold**\n# ## Subheading\n# - item 1"
        );
        let lines: Vec<&str> = commented.split('\n').collect();
        let restored = uncomment_markdown_lines(&lines);
        assert_eq!(restored, md);
    }
}
