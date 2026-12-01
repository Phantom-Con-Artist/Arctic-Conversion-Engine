/// Bijective `# ` commenting for Markdown and Raw cells in `.py` files.
///
/// Emit rule:
/// - Empty line `""` -> `"#"`
/// - Non-empty line `s` -> `"# {s}"`
///
/// Parse rule:
/// - `"# "` prefix -> strip `"# "`
/// - `"#"` prefix -> strip `"#"`
/// - Otherwise -> keep line verbatim (tolerant for hand-edited files)
pub fn comment_markdown_source(source: &str) -> String {
    if source.is_empty() {
        return String::new();
    }
    source
        .split('\n')
        .map(|line| {
            if line.is_empty() {
                "#".to_string()
            } else {
                format!("# {line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn uncomment_markdown_lines(lines: &[&str]) -> String {
    lines
        .iter()
        .map(|line| {
            if let Some(rest) = line.strip_prefix("# ") {
                rest
            } else if let Some(rest) = line.strip_prefix('#') {
                rest
            } else {
                *line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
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
