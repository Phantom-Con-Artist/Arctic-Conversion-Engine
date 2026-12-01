use std::collections::HashSet;

use serde_json::Map;

use crate::id::{generate_deterministic_id, is_valid_cell_id};
use crate::ir::{CellIR, CellType, ConvertOptions, Diagnostic, EngineResult, NotebookIR, Severity};
use crate::normalize::normalize_input;
use crate::py::frontmatter::parse_frontmatter;
use crate::py::header::parse_cell_header;
use crate::py::lexer::lex_lines_with_info;
use crate::py::magic::restore_code_from_py;
use crate::py::markdown::uncomment_markdown_lines;
use crate::EngineError;

/// Parse a Percent-format (or plain) `.py` script into a `NotebookIR`.
pub fn parse_py(
    py_source: &str,
    options: &ConvertOptions,
) -> Result<EngineResult<NotebookIR>, EngineError> {
    parse_py_noting_ids(py_source, options, &mut HashSet::new())
}

/// Also tells which ids were written in the file, rather than made up here.
pub(crate) fn parse_py_noting_ids(
    py_source: &str,
    options: &ConvertOptions,
    written_ids: &mut HashSet<String>,
) -> Result<EngineResult<NotebookIR>, EngineError> {
    let (normalized, _) = normalize_input(py_source);
    let mut diagnostics = Vec::new();

    if normalized.is_empty() {
        return Ok(EngineResult::ok(NotebookIR::default()));
    }

    // Remove a single trailing newline at EOF so `split('\n')` does not invent a phantom blank line.
    let body = normalized.strip_suffix('\n').unwrap_or(&normalized);
    let all_lines: Vec<&str> = body.split('\n').collect();

    // 1. Optional YAML frontmatter at top of file.
    let fm = parse_frontmatter(&all_lines);
    diagnostics.extend(fm.diagnostics);
    let remaining_text = if fm.consumed_lines >= all_lines.len() {
        ""
    } else {
        // Slice remaining lines cleanly via join on LF.
        // We lex only the post-frontmatter slice so line numbers remain accurate via offset.
        &all_lines[fm.consumed_lines..].join("\n")
    };

    if remaining_text.is_empty() {
        return Ok(EngineResult::with_diagnostics(
            NotebookIR {
                nbformat: 4,
                nbformat_minor: 5,
                metadata: fm.metadata,
                cells: Vec::new(),
            },
            diagnostics,
        ));
    }

    // 2. Lex lines with stateful Python string tracking.
    let lex_result = lex_lines_with_info(remaining_text);
    if let Some(open_line) = lex_result.unclosed_string_line {
        diagnostics.push(Diagnostic {
            severity: Severity::Warning,
            code: "UNCLOSED_STRING_LITERAL".to_string(),
            message: format!(
                "Unclosed multiline string literal starting at line {} reached EOF; subsequent '# %%' markers may have been treated as string text.",
                open_line + fm.consumed_lines
            ),
            line: Some(open_line + fm.consumed_lines),
            cell_index: None,
        });
    }
    let lexed = lex_result.lines;
    let delim_indices: Vec<usize> = lexed
        .iter()
        .enumerate()
        .filter(|(_, l)| l.is_cell_delimiter)
        .map(|(idx, _)| idx)
        .collect();

    let mut used_ids: HashSet<String> = HashSet::new();
    let mut cells: Vec<CellIR> = Vec::new();

    // Case A: Plain Python file without any `# %%` markers -> single code cell.
    if delim_indices.is_empty() {
        let source = restore_code_from_py(remaining_text, options.magic_policy);
        let id = generate_deterministic_id(0, "code", &source, &mut used_ids);
        cells.push(CellIR {
            id,
            cell_type: CellType::Code,
            source,
            metadata: Map::new(),
            execution_count: None,
            outputs: Some(Vec::new()),
            attachments: None,
        });
        return Ok(EngineResult::with_diagnostics(
            NotebookIR {
                nbformat: 4,
                nbformat_minor: 5,
                metadata: fm.metadata,
                cells,
            },
            diagnostics,
        ));
    }

    // Case B: Content before the first `# %%` marker (if non-whitespace) becomes an implicit first code cell.
    let first_delim = delim_indices[0];
    if first_delim > 0 {
        let pre_lines: Vec<&str> = lexed[..first_delim].iter().map(|l| l.text).collect();
        let trimmed = trim_trailing_separator_blank(&pre_lines);
        if trimmed.iter().any(|l| !l.trim().is_empty()) {
            let raw_src = trimmed.join("\n");
            let source = restore_code_from_py(&raw_src, options.magic_policy);
            let id = generate_deterministic_id(cells.len(), "code", &source, &mut used_ids);
            cells.push(CellIR {
                id,
                cell_type: CellType::Code,
                source,
                metadata: Map::new(),
                execution_count: None,
                outputs: Some(Vec::new()),
                attachments: None,
            });
        }
    }

    // Case C: Explicit `# %%` cells.
    for (pos, &start_idx) in delim_indices.iter().enumerate() {
        let end_idx = delim_indices
            .get(pos + 1)
            .copied()
            .unwrap_or(lexed.len());
        let header_line = lexed[start_idx].text;
        let line_number = lexed[start_idx].line_number + fm.consumed_lines;
        let cell_index = cells.len();

        let parsed_header = parse_cell_header(header_line, line_number, cell_index);
        diagnostics.extend(parsed_header.diagnostics);

        let raw_body_lines: Vec<&str> = lexed[start_idx + 1..end_idx]
            .iter()
            .map(|l| l.text)
            .collect();

        // Strip a single blank separator line between cells (emitted by `emit_py`),
        // while preserving any intentional internal or extra blank lines.
        let body_lines = if pos + 1 < delim_indices.len() {
            trim_trailing_separator_blank(&raw_body_lines)
        } else {
            &raw_body_lines[..]
        };

        let source = match parsed_header.cell_type {
            CellType::Code => {
                let raw_src = body_lines.join("\n");
                restore_code_from_py(&raw_src, options.magic_policy)
            }
            CellType::Markdown | CellType::Raw => uncomment_markdown_lines(body_lines),
        };

        let cell_type_str = match parsed_header.cell_type {
            CellType::Code => "code",
            CellType::Markdown => "markdown",
            CellType::Raw => "raw",
        };

        let id = match parsed_header.id {
            Some(candidate) if is_valid_cell_id(&candidate) && used_ids.insert(candidate.clone()) => {
                written_ids.insert(candidate.clone());
                candidate
            }
            Some(bad_or_dup) if options.generate_missing_ids => {
                let generated =
                    generate_deterministic_id(cell_index, cell_type_str, &source, &mut used_ids);
                diagnostics.push(Diagnostic {
                    severity: Severity::Warning,
                    code: "AUTO_GENERATED_ID".to_string(),
                    message: format!(
                        "Replaced invalid or duplicate cell ID '{bad_or_dup}' with '{generated}'"
                    ),
                    line: Some(line_number),
                    cell_index: Some(cell_index),
                });
                generated
            }
            Some(bad_or_dup) => return Err(EngineError::InvalidCellId(bad_or_dup)),
            None if options.generate_missing_ids => {
                generate_deterministic_id(cell_index, cell_type_str, &source, &mut used_ids)
            }
            None => return Err(EngineError::InvalidCellId(String::new())),
        };

        let outputs = if parsed_header.cell_type == CellType::Code {
            Some(Vec::new())
        } else {
            None
        };

        cells.push(CellIR {
            id,
            cell_type: parsed_header.cell_type,
            source,
            metadata: parsed_header.metadata,
            execution_count: None,
            outputs,
            attachments: if parsed_header.cell_type == CellType::Code { None } else { parsed_header.attachments },
        });
    }

    Ok(EngineResult::with_diagnostics(
        NotebookIR {
            nbformat: 4,
            nbformat_minor: 5,
            metadata: fm.metadata,
            cells,
        },
        diagnostics,
    ))
}

/// Remove at most one trailing blank line used as a visual separator before the next `# %%`.
fn trim_trailing_separator_blank<'a>(lines: &'a [&'a str]) -> &'a [&'a str] {
    if let Some(last) = lines.last() {
        if last.is_empty() {
            return &lines[..lines.len() - 1];
        }
    }
    lines
}
