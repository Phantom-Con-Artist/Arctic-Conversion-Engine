use crate::ir::{Diagnostic, MagicPolicy, Severity};
use crate::py::lexer::{is_delimiter_line, is_header_with_id, lex_lines};
use crate::py::markdown::{comment_line, uncomment_line};

fn starts_with_ident_char(s: &str) -> bool {
    s.as_bytes()
        .first()
        .map(|b| b.is_ascii_alphabetic() || *b == b'_')
        .unwrap_or(false)
}

/// Check whether a line is a raw IPython cell magic header (`%%<ident>...`).
pub fn is_cell_magic_line(line: &str) -> bool {
    line.strip_prefix("%%")
        .map(starts_with_ident_char)
        .unwrap_or(false)
}

/// Check whether a code cell starts with an IPython cell magic (`%%<ident>`).
pub fn is_cell_magic(source: &str) -> bool {
    source
        .lines()
        .find(|l| !l.trim().is_empty())
        .map(is_cell_magic_line)
        .unwrap_or(false)
}

/// Check whether a single line is an IPython line magic (`%<ident>...`), shell command (`!...`),
/// or introspection query (`?obj`, `obj?`, `obj??`).
pub fn is_line_magic_or_shell(line: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.starts_with("%%") {
        return false;
    }
    if let Some(after) = trimmed.strip_prefix('%') {
        return starts_with_ident_char(after);
    }
    if trimmed.starts_with('!') {
        return true;
    }
    if let Some(after) = trimmed.strip_prefix('?') {
        return starts_with_ident_char(after) || after.starts_with('?');
    }
    // Suffix introspection: `foo?` or `foo??` (not inside a comment).
    let trimmed_end = trimmed.trim_end();
    if !trimmed_end.starts_with('#') && trimmed_end.ends_with('?') {
        let base = trimmed_end.trim_end_matches('?');
        if !base.is_empty()
            && base
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.'))
        {
            return true;
        }
    }
    false
}

/// Strip any chain of `# ` prefixes and return `(depth, remainder)`.
fn strip_hash_space_chain(mut line: &str) -> (usize, &str) {
    let mut depth = 0usize;
    while let Some(rest) = line.strip_prefix("# ") {
        depth += 1;
        line = rest;
    }
    (depth, line)
}

/// True if the cell's first non-empty line is a raw cell magic OR an already-commented cell magic
/// (`# %%bash`, `# # %%bash`, ...), which must be shifted by one `# ` level on emit for bijection.
/// A lone `#` is what an empty line becomes, so it counts as empty here.
fn cell_matches_magic_chain(source: &str) -> Option<usize> {
    let (depth, rest) = source
        .split('\n')
        .map(strip_hash_space_chain)
        .find(|(_, rest)| !rest.trim().is_empty() && *rest != "#")?;
    is_cell_magic_line(rest).then_some(depth)
}

/// Lines that get one more `# ` in the `.py`, and lose it on the way back: magics, every
/// spelling of the cell marker, and both with any number of `# ` before them already.
fn is_escaped_line(mut line: &str, in_normal_state: bool) -> bool {
    loop {
        if in_normal_state && (is_delimiter_line(line) || is_line_magic_or_shell(line)) {
            return true;
        }
        // Even inside a string: in a file, a marker with an id always starts a cell
        if is_header_with_id(line) {
            return true;
        }
        match line.strip_prefix("# ") {
            Some(rest) => line = rest,
            None => return false,
        }
    }
}

/// Transform a code cell's source when emitting `.ipynb` -> `.py` according to `MagicPolicy`.
pub fn transform_code_for_py(
    source: &str,
    policy: MagicPolicy,
    cell_index: usize,
    diagnostics: &mut Vec<Diagnostic>,
) -> String {
    match policy {
        MagicPolicy::Preserve => source.to_string(),
        MagicPolicy::Comment => {
            if cell_matches_magic_chain(source).is_some() {
                source.split('\n').map(comment_line).collect::<Vec<_>>().join("\n")
            } else {
                lex_lines(source)
                    .into_iter()
                    .map(|ll| {
                        if is_escaped_line(ll.text, ll.in_normal_state) {
                            if !ll.in_normal_state {
                                diagnostics.push(Diagnostic {
                                    severity: Severity::Warning,
                                    code: "ESCAPED_MARKER_IN_STRING".to_string(),
                                    message: "A line inside a string looks like a cell marker with an id, so it gets a '# ' in the .py.".to_string(),
                                    line: None,
                                    cell_index: Some(cell_index),
                                });
                            }
                            format!("# {}", ll.text)
                        } else {
                            ll.text.to_string()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        }
        MagicPolicy::Strip => {
            if is_cell_magic(source) {
                diagnostics.push(Diagnostic {
                    severity: Severity::Info,
                    code: "STRIPPED_CELL_MAGIC".to_string(),
                    message: "Stripped cell magic block under MagicPolicy::Strip.".to_string(),
                    line: None,
                    cell_index: Some(cell_index),
                });
                return String::new();
            }
            let mut kept = Vec::new();
            let mut stripped_count = 0usize;
            for line in source.split('\n') {
                if is_line_magic_or_shell(line) {
                    stripped_count += 1;
                } else {
                    kept.push(line);
                }
            }
            if stripped_count > 0 {
                diagnostics.push(Diagnostic {
                    severity: Severity::Info,
                    code: "STRIPPED_MAGIC".to_string(),
                    message: format!(
                        "Stripped {stripped_count} magic/shell line(s) under MagicPolicy::Strip."
                    ),
                    line: None,
                    cell_index: Some(cell_index),
                });
            }
            kept.join("\n")
        }
        MagicPolicy::Ipython => {
            if is_cell_magic(source) {
                let mut lines = source.split('\n');
                let first = lines.next().unwrap_or("");
                let body = lines.collect::<Vec<_>>().join("\n");
                let after = first.trim_start().strip_prefix("%%").unwrap_or("");
                let (name, args) = split_magic_name_args(after);
                return format!(
                    "get_ipython().run_cell_magic({}, {}, {})",
                    py_quote(name),
                    py_quote(args),
                    py_quote(&body)
                );
            }
            source
                .split('\n')
                .map(|line| {
                    let indent_len = line.len() - line.trim_start().len();
                    let indent = &line[..indent_len];
                    let trimmed = &line[indent_len..];
                    if let Some(cmd) = trimmed.strip_prefix('!') {
                        format!("{indent}get_ipython().system({})", py_quote(cmd.trim_start()))
                    } else if let Some(after) = trimmed.strip_prefix('%') {
                        if starts_with_ident_char(after) {
                            let (name, args) = split_magic_name_args(after);
                            format!(
                                "{indent}get_ipython().run_line_magic({}, {})",
                                py_quote(name),
                                py_quote(args)
                            )
                        } else {
                            line.to_string()
                        }
                    } else {
                        line.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
    }
}

/// Restore IPython magics when parsing `.py` -> `.ipynb` under `MagicPolicy::Comment`
/// or `MagicPolicy::Ipython`.
pub fn restore_code_from_py(source: &str, policy: MagicPolicy) -> String {
    if policy == MagicPolicy::Ipython {
        return restore_ipython_calls(source);
    }
    if policy != MagicPolicy::Comment {
        return source.to_string();
    }

    if let Some(depth) = cell_matches_magic_chain(source) {
        if depth >= 1 {
            return source.split('\n').map(uncomment_line).collect::<Vec<_>>().join("\n");
        }
    }

    lex_lines(source)
        .into_iter()
        .map(|ll| match ll.text.strip_prefix("# ") {
            Some(rest) if is_escaped_line(rest, ll.in_normal_state) => rest,
            _ => ll.text,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn split_magic_name_args(s: &str) -> (&str, &str) {
    match s.find(|c: char| c.is_whitespace()) {
        Some(idx) => (&s[..idx], s[idx..].trim()),
        None => (s, ""),
    }
}

fn py_quote(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| format!("\"{s}\""))
}

/// Reverse `get_ipython().run_cell_magic(...)`, `run_line_magic(...)`, and `system(...)`
/// back to `%%...`, `%...`, and `!...` when `MagicPolicy::Ipython` is active.
fn restore_ipython_calls(source: &str) -> String {
    let trimmed = source.trim();
    if let Some(inner) = trimmed
        .strip_prefix("get_ipython().run_cell_magic(")
        .and_then(|s| s.strip_suffix(')'))
    {
        if let Ok(serde_json::Value::Array(args)) =
            serde_json::from_str::<serde_json::Value>(&format!("[{inner}]"))
        {
            if args.len() == 3 {
                if let (Some(name), Some(magic_args), Some(body)) = (
                    args[0].as_str(),
                    args[1].as_str(),
                    args[2].as_str(),
                ) {
                    let header = if magic_args.is_empty() {
                        format!("%%{name}")
                    } else {
                        format!("%%{name} {magic_args}")
                    };
                    return if body.is_empty() {
                        header
                    } else {
                        format!("{header}\n{body}")
                    };
                }
            }
        }
    }

    source
        .split('\n')
        .map(|line| {
            let indent_len = line.len() - line.trim_start().len();
            let indent = &line[..indent_len];
            let rest = line[indent_len..].trim_end();

            if let Some(inner) = rest
                .strip_prefix("get_ipython().system(")
                .and_then(|s| s.strip_suffix(')'))
            {
                if let Ok(serde_json::Value::String(cmd)) = serde_json::from_str(inner) {
                    return format!("{indent}!{cmd}");
                }
            }

            if let Some(inner) = rest
                .strip_prefix("get_ipython().run_line_magic(")
                .and_then(|s| s.strip_suffix(')'))
            {
                if let Ok(serde_json::Value::Array(args)) =
                    serde_json::from_str(&format!("[{inner}]"))
                {
                    if args.len() == 2 {
                        if let (Some(name), Some(magic_args)) =
                            (args[0].as_str(), args[1].as_str())
                        {
                            return if magic_args.is_empty() {
                                format!("{indent}%{name}")
                            } else {
                                format!("{indent}%{name} {magic_args}")
                            };
                        }
                    }
                }
            }

            line.to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_and_restores_line_and_cell_magics() {
        let mut diags = Vec::new();
        let line_src = "%matplotlib inline\n!pip install numpy\nx = 1";
        let py = transform_code_for_py(line_src, MagicPolicy::Comment, 0, &mut diags);
        assert_eq!(py, "# %matplotlib inline\n# !pip install numpy\nx = 1");
        assert_eq!(restore_code_from_py(&py, MagicPolicy::Comment), line_src);

        let cell_src = "%%bash\necho hello\nls -la";
        let py_cell = transform_code_for_py(cell_src, MagicPolicy::Comment, 1, &mut diags);
        assert_eq!(py_cell, "# %%bash\n# echo hello\n# ls -la");
        assert_eq!(restore_code_from_py(&py_cell, MagicPolicy::Comment), cell_src);
    }

    #[test]
    fn real_comments_resembling_magics_round_trip_losslessly() {
        let mut diags = Vec::new();
        let src = "# !important: do not delete\n# %matplotlib inline\n# % of users\n# normal comment";
        let py = transform_code_for_py(src, MagicPolicy::Comment, 0, &mut diags);
        assert_eq!(
            py,
            "# # !important: do not delete\n# # %matplotlib inline\n# % of users\n# normal comment"
        );
        assert_eq!(restore_code_from_py(&py, MagicPolicy::Comment), src);
    }

    #[test]
    fn ipython_policy_rewrites_magics() {
        let mut diags = Vec::new();
        let src = "%matplotlib inline\n!ls -la";
        let py = transform_code_for_py(src, MagicPolicy::Ipython, 0, &mut diags);
        assert_eq!(
            py,
            "get_ipython().run_line_magic(\"matplotlib\", \"inline\")\nget_ipython().system(\"ls -la\")"
        );
    }
}
