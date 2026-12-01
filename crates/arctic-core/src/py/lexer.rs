/// Stateful, tolerant Python line lexer for locating `# %%` cell boundaries.
///
/// Tracks multiline string literals (`"""..."""`, `'''...'''`, plus backslash-continued
/// single-line strings) so `# %%` inside string literals never splits a cell, while
/// tolerating IPython magics, non-Python cell magics, and work-in-progress syntax errors.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LexState {
    Normal,
    SingleQuote { raw: bool },
    DoubleQuote { raw: bool },
    TripleSingle { raw: bool },
    TripleDouble { raw: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexedLine<'a> {
    /// 1-based line number in the normalized input.
    pub line_number: usize,
    /// Line text without trailing `\n`.
    pub text: &'a str,
    /// True iff the lexer was in `Normal` state at column 0 (not inside a multiline string).
    pub in_normal_state: bool,
    /// True iff the lexer was in `Normal` state at column 0 and the line is a `# %%` delimiter.
    pub is_cell_delimiter: bool,
}

/// Check if a line at column 0 is a valid `# %%` (or `#%%`) cell delimiter.
/// Requires `%%` to be followed by end-of-line, whitespace, or `[` so commented cell magics
/// like `# %%bash` or `# %%time` are NOT misclassified as cell delimiters.
pub fn is_delimiter_line(line: &str) -> bool {
    let Some(after_hash) = line.strip_prefix('#') else {
        return false;
    };
    let trimmed = after_hash.trim_start_matches([' ', '\t']);
    let Some(after_pct) = trimmed.strip_prefix("%%") else {
        return false;
    };
    matches!(
        after_pct.as_bytes().first(),
        None | Some(b' ') | Some(b'\t') | Some(b'[')
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexResult<'a> {
    pub lines: Vec<LexedLine<'a>>,
    /// 1-based line number where an unclosed multiline string began, if EOF was reached inside one.
    pub unclosed_string_line: Option<usize>,
}

/// Lex LF-normalized Python source into annotated lines plus unclosed-string detection.
pub fn lex_lines_with_info(source: &str) -> LexResult<'_> {
    let mut state = LexState::Normal;
    let mut string_open_line: Option<usize> = None;
    let mut out = Vec::new();

    for (idx, line) in source.split('\n').enumerate() {
        let line_number = idx + 1;
        let in_normal = state == LexState::Normal;
        let is_delim = in_normal && is_delimiter_line(line);

        out.push(LexedLine {
            line_number,
            text: line,
            in_normal_state: in_normal,
            is_cell_delimiter: is_delim,
        });

        // Delimiter lines are always comments, so state remains Normal.
        if !is_delim {
            let next_state = advance_line_state(state, line);
            if state == LexState::Normal && next_state != LexState::Normal {
                string_open_line = Some(line_number);
            } else if next_state == LexState::Normal {
                string_open_line = None;
            }
            state = next_state;
        }
    }

    LexResult {
        lines: out,
        unclosed_string_line: if state != LexState::Normal {
            string_open_line
        } else {
            None
        },
    }
}

/// Lex LF-normalized Python source into annotated lines.
pub fn lex_lines(source: &str) -> Vec<LexedLine<'_>> {
    lex_lines_with_info(source).lines
}

fn is_string_prefix_char(b: u8) -> bool {
    matches!(b, b'r' | b'R' | b'f' | b'F' | b'b' | b'B' | b'u' | b'U')
}

fn advance_line_state(mut state: LexState, line: &str) -> LexState {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        match state {
            LexState::Normal => {
                let b = bytes[i];
                if b == b'#' {
                    // Rest of line is a comment.
                    break;
                }
                if b == b'\'' || b == b'"' {
                    let raw = has_raw_prefix(bytes, i);
                    let quote = b;
                    if i + 2 < len && bytes[i + 1] == quote && bytes[i + 2] == quote {
                        state = if quote == b'\'' {
                            LexState::TripleSingle { raw }
                        } else {
                            LexState::TripleDouble { raw }
                        };
                        i += 3;
                    } else {
                        state = if quote == b'\'' {
                            LexState::SingleQuote { raw }
                        } else {
                            LexState::DoubleQuote { raw }
                        };
                        i += 1;
                    }
                    continue;
                }
                i += 1;
            }
            LexState::SingleQuote { .. } => {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'\'' {
                    state = LexState::Normal;
                }
                i += 1;
            }
            LexState::DoubleQuote { .. } => {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    state = LexState::Normal;
                }
                i += 1;
            }
            LexState::TripleSingle { .. } => {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if i + 2 < len && bytes[i] == b'\'' && bytes[i + 1] == b'\'' && bytes[i + 2] == b'\''
                {
                    state = LexState::Normal;
                    i += 3;
                    continue;
                }
                i += 1;
            }
            LexState::TripleDouble { .. } => {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if i + 2 < len && bytes[i] == b'"' && bytes[i + 1] == b'"' && bytes[i + 2] == b'"' {
                    state = LexState::Normal;
                    i += 3;
                    continue;
                }
                i += 1;
            }
        }
    }

    // Single-line strings only persist across newlines if ended with an odd number of backslashes.
    match state {
        LexState::SingleQuote { .. } | LexState::DoubleQuote { .. } => {
            let trailing_backslashes = bytes.iter().rev().take_while(|&&b| b == b'\\').count();
            if trailing_backslashes % 2 == 0 {
                LexState::Normal
            } else {
                state
            }
        }
        other => other,
    }
}

/// Inspect up to 2 prefix characters immediately preceding a quote to see if it's a raw string.
fn has_raw_prefix(bytes: &[u8], quote_idx: usize) -> bool {
    let mut start = quote_idx;
    while start > 0 && quote_idx - start < 2 && is_string_prefix_char(bytes[start - 1]) {
        start -= 1;
    }
    // Ensure the prefix isn't part of a larger identifier (e.g., `var"..."`).
    if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_') {
        return false;
    }
    bytes[start..quote_idx]
        .iter()
        .any(|&b| b == b'r' || b == b'R')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_delimiter_inside_triple_quoted_string() {
        let src = "# %%\nquery = \"\"\"\n# %%\nSELECT 1;\n\"\"\"\n# %%\nx = 2";
        let lexed = lex_lines(src);
        let delims: Vec<usize> = lexed
            .iter()
            .filter(|l| l.is_cell_delimiter)
            .map(|l| l.line_number)
            .collect();
        assert_eq!(delims, vec![1, 6]);
    }

    #[test]
    fn ignores_indented_delimiter_and_commented_cell_magic() {
        let src = "# %%\ndef f():\n    # %% not a cell\n    pass\n# %%bash\n# echo hi\n# %% [markdown]\n# Hi";
        let lexed = lex_lines(src);
        let delims: Vec<usize> = lexed
            .iter()
            .filter(|l| l.is_cell_delimiter)
            .map(|l| l.line_number)
            .collect();
        assert_eq!(delims, vec![1, 7]);
    }

    #[test]
    fn handles_escaped_quotes_and_raw_strings() {
        let src = "# %%\ns = r\"\"\"\\\"\n# %%\n\"\"\"\n# %%\nprint(s)";
        let lexed = lex_lines(src);
        let delims: Vec<usize> = lexed
            .iter()
            .filter(|l| l.is_cell_delimiter)
            .map(|l| l.line_number)
            .collect();
        assert_eq!(delims, vec![1, 5]);
    }
}
