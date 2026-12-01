/// Stateful, tolerant Python line lexer for locating `# %%` cell boundaries.
///
/// Tracks multiline string literals (`"""..."""`, `'''...'''`, backslash-continued
/// single-line strings, and PEP 701 Python 3.12+ nested f-strings like `f"""{"""inner"""}"""`)
/// so `# %%` inside string literals never splits a cell, while tolerating IPython magics,
/// non-Python cell magics, and work-in-progress syntax errors.

use crate::py::header::parse_cell_header;
use crate::py::magic::is_line_magic_or_shell;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StringKind {
    quote: u8, // b'\'' or b'"'
    triple: bool,
    fstring: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ContextFrame {
    /// Inside a string literal.
    String(StringKind),
    /// Inside an `{ ... }` expression embedded within an f-string (tracks nested brackets).
    FStringExpr { depth: usize },
    /// After the `:` of such an expression: plain text, where `#` and quotes mean nothing.
    FormatSpec,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexedLine<'a> {
    /// 1-based line number in the normalized input.
    pub line_number: usize,
    /// Line text without trailing `\n`.
    pub text: &'a str,
    /// True iff the lexer was at top-level (not inside any string/f-string) at column 0.
    pub in_normal_state: bool,
    /// True iff the lexer was in `Normal` state at column 0 and the line is a `# %%` delimiter.
    pub is_cell_delimiter: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexResult<'a> {
    pub lines: Vec<LexedLine<'a>>,
    /// 1-based line number where an unclosed multiline string began, if EOF was reached inside one.
    pub unclosed_string_line: Option<usize>,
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

/// A marker whose header carries a cell id. Only a person's own text can look like one by
/// accident, and the emitter escapes that, so it always starts a cell: code that was never
/// finished cannot take in the cells after it.
pub fn is_header_with_id(line: &str) -> bool {
    is_delimiter_line(line) && parse_cell_header(line, 0, 0).id.is_some()
}

/// Lex a whole LF-normalized `.py` file into annotated lines plus unclosed-string detection.
pub fn lex_lines_with_info(source: &str) -> LexResult<'_> {
    lex(source, true)
}

/// Lex one cell's LF-normalized source. Nothing inside it ends it.
pub fn lex_lines(source: &str) -> Vec<LexedLine<'_>> {
    lex(source, false).lines
}

fn lex(source: &str, whole_file: bool) -> LexResult<'_> {
    let mut stack: Vec<ContextFrame> = Vec::new();
    let mut string_open_line: Option<usize> = None;
    let mut first_unclosed: Option<usize> = None;
    let mut out = Vec::new();

    for (idx, line) in source.split('\n').enumerate() {
        let line_number = idx + 1;
        if whole_file && !stack.is_empty() && is_header_with_id(line) {
            first_unclosed = first_unclosed.or(string_open_line);
            stack.clear();
        }
        let in_normal = stack.is_empty();
        let is_delim = in_normal && is_delimiter_line(line);

        out.push(LexedLine {
            line_number,
            text: line,
            in_normal_state: in_normal,
            is_cell_delimiter: is_delim,
        });

        // Delimiters are comments, and magics are not Python: neither opens a string.
        // A magic must read the same here as after it was commented out.
        if !is_delim && !(in_normal && is_line_magic_or_shell(line)) {
            let was_empty = stack.is_empty();
            advance_line_stack(&mut stack, line);
            if was_empty && !stack.is_empty() {
                string_open_line = Some(line_number);
            } else if stack.is_empty() {
                string_open_line = None;
            }
        }
    }

    if !stack.is_empty() {
        first_unclosed = first_unclosed.or(string_open_line);
    }
    LexResult {
        lines: out,
        unclosed_string_line: first_unclosed,
    }
}

fn is_string_prefix_char(b: u8) -> bool {
    matches!(b, b'r' | b'R' | b'f' | b'F' | b'b' | b'B' | b'u' | b'U' | b't' | b'T')
}

/// Inspect up to 2 prefix characters immediately preceding a quote.
/// Returns `is_fstring`.
fn inspect_string_prefix(bytes: &[u8], quote_idx: usize) -> bool {
    let mut start = quote_idx;
    while start > 0 && quote_idx - start < 2 && is_string_prefix_char(bytes[start - 1]) {
        start -= 1;
    }
    if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_') {
        return false;
    }
    bytes[start..quote_idx]
        .iter()
        .any(|&b| matches!(b, b'f' | b'F' | b't' | b'T'))
}

fn enclosing_string(stack: &[ContextFrame]) -> Option<StringKind> {
    stack.iter().rev().find_map(|f| match f {
        ContextFrame::String(kind) => Some(*kind),
        _ => None,
    })
}

/// How many bytes at `i` close the string around an expression, if they do.
fn closes_enclosing_string(stack: &[ContextFrame], bytes: &[u8], i: usize) -> Option<usize> {
    let kind = enclosing_string(stack)?;
    let width = if kind.triple { 3 } else { 1 };
    let found = bytes.get(i..i + width)?;
    found.iter().all(|&b| b == kind.quote).then_some(width)
}

/// Leave the innermost string and everything inside it.
fn unwind_string(stack: &mut Vec<ContextFrame>) {
    while let Some(frame) = stack.pop() {
        if matches!(frame, ContextFrame::String(_)) {
            break;
        }
    }
}

fn advance_line_stack(stack: &mut Vec<ContextFrame>, line: &str) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        match stack.last_mut() {
            None | Some(ContextFrame::FStringExpr { .. }) => {
                let b = bytes[i];
                if b == b'#' {
                    // Comment runs to end of line.
                    break;
                }
                if let Some(ContextFrame::FStringExpr { depth }) = stack.last_mut() {
                    match b {
                        b'}' if *depth == 0 => {
                            stack.pop();
                            i += 1;
                            continue;
                        }
                        b':' if *depth == 0 => {
                            stack.push(ContextFrame::FormatSpec);
                            i += 1;
                            continue;
                        }
                        b'{' | b'(' | b'[' => {
                            *depth += 1;
                            i += 1;
                            continue;
                        }
                        b'}' | b')' | b']' => {
                            *depth = depth.saturating_sub(1);
                            i += 1;
                            continue;
                        }
                        _ => {}
                    }
                }
                if b == b'\'' || b == b'"' {
                    let fstring = inspect_string_prefix(bytes, i);
                    let quote = b;
                    let triple =
                        i + 2 < len && bytes[i + 1] == quote && bytes[i + 2] == quote;
                    stack.push(ContextFrame::String(StringKind {
                        quote,
                        triple,
                        fstring,
                    }));
                    i += if triple { 3 } else { 1 };
                    continue;
                }
                i += 1;
            }
            Some(ContextFrame::FormatSpec) => {
                let b = bytes[i];
                if b == b'\\' {
                    i += 2;
                } else if b == b'}' {
                    stack.pop();
                    stack.pop();
                    i += 1;
                } else if b == b'{' {
                    stack.push(ContextFrame::FStringExpr { depth: 0 });
                    i += 1;
                } else if let Some(width) = closes_enclosing_string(stack, bytes, i) {
                    // Unfinished: the string ends before the expression does
                    unwind_string(stack);
                    i += width;
                } else {
                    i += 1;
                }
            }
            Some(ContextFrame::String(kind)) => {
                let kind = *kind;
                let b = bytes[i];
                if b == b'\\' {
                    i += 2;
                    continue;
                }
                if kind.fstring && b == b'{' {
                    // `{{` is a literal brace inside an f-string.
                    if i + 1 < len && bytes[i + 1] == b'{' {
                        i += 2;
                        continue;
                    }
                    stack.push(ContextFrame::FStringExpr { depth: 0 });
                    i += 1;
                    continue;
                }
                if kind.triple {
                    if i + 2 < len
                        && bytes[i] == kind.quote
                        && bytes[i + 1] == kind.quote
                        && bytes[i + 2] == kind.quote
                    {
                        stack.pop();
                        i += 3;
                        continue;
                    }
                } else if b == kind.quote {
                    stack.pop();
                    i += 1;
                    continue;
                }
                i += 1;
            }
        }
    }

    // A format spec ends with its line unless the f-string may go on.
    if stack.last() == Some(&ContextFrame::FormatSpec) && !matches!(enclosing_string(stack), Some(k) if k.triple) {
        unwind_string(stack);
    }

    // Single-line (non-triple) strings only persist across newlines if ended with an odd number of backslashes.
    if let Some(ContextFrame::String(kind)) = stack.last() {
        if !kind.triple {
            let trailing_backslashes = bytes.iter().rev().take_while(|&&b| b == b'\\').count();
            if trailing_backslashes % 2 == 0 {
                stack.pop();
            }
        }
    }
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

    #[test]
    fn handles_pep701_nested_same_quote_triple_fstrings() {
        let src = "# %%\nmsg = f\"\"\"{f\"\"\"inner\n# %%\n\"\"\"}\n# %%\nstill outer\"\"\"\n# %%\nx = 1";
        let res = lex_lines_with_info(src);
        assert_eq!(res.unclosed_string_line, None);
        let delims: Vec<usize> = res
            .lines
            .iter()
            .filter(|l| l.is_cell_delimiter)
            .map(|l| l.line_number)
            .collect();
        assert_eq!(delims, vec![1, 7]);
    }
}
