use crate::ir::{
    CellType, ConvertOptions, Diagnostic, EngineResult, MetadataPolicy, NotebookIR, Severity,
};
use crate::normalize::{apply_line_endings, sort_keys};
use crate::py::frontmatter::emit_frontmatter;
use crate::py::header::emit_cell_header;
use crate::py::magic::transform_code_for_py;
use crate::py::markdown::comment_markdown_source;
use crate::EngineError;

/// Emit a `NotebookIR` as a Percent-format `.py` script.
pub fn emit_py(
    notebook: &NotebookIR,
    options: &ConvertOptions,
) -> Result<EngineResult<String>, EngineError> {
    let mut out = String::new();
    let mut diagnostics: Vec<Diagnostic> = Vec::new();

    // Warn if the notebook declares a non-Python kernel language (e.g., R, Julia, C++, JS).
    if let Some(lang) = detect_declared_language(notebook) {
        if !lang.eq_ignore_ascii_case("python") && !lang.eq_ignore_ascii_case("python3") {
            diagnostics.push(Diagnostic {
                severity: Severity::Warning,
                code: "NON_PYTHON_KERNEL".to_string(),
                message: format!(
                    "Notebook declares non-Python kernel language '{lang}'; emitting Python-style '# %%' comments."
                ),
                line: None,
                cell_index: None,
            });
        }
    }

    if options.metadata_policy == MetadataPolicy::All {
        if let Some(fm) = emit_frontmatter(&sort_keys(&notebook.metadata)) {
            out.push_str(&fm);
            if !notebook.cells.is_empty() {
                out.push('\n');
            }
        }
    }

    for (idx, cell) in notebook.cells.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }

        let header = emit_cell_header(
            cell.cell_type,
            &cell.id,
            &sort_keys(&cell.metadata),
            cell.attachments
                .as_ref()
                .filter(|a| options.embed_attachments && !a.is_empty())
                .map(sort_keys)
                .as_ref(),
            options.metadata_policy,
        );
        out.push_str(&header);
        out.push('\n');

        let rendered_body = match cell.cell_type {
            CellType::Code => {
                transform_code_for_py(&cell.source, options.magic_policy, idx, &mut diagnostics)
            }
            CellType::Markdown | CellType::Raw => comment_markdown_source(&cell.source),
        };

        if !rendered_body.is_empty() {
            out.push_str(&rendered_body);
            out.push('\n');
        }
    }

    let final_text = apply_line_endings(&out, options.line_endings, false);
    Ok(EngineResult::with_diagnostics(final_text, diagnostics))
}

fn detect_declared_language(notebook: &NotebookIR) -> Option<&str> {
    notebook
        .metadata
        .get("kernelspec")
        .and_then(|k| k.get("language"))
        .and_then(|v| v.as_str())
        .or_else(|| {
            notebook
                .metadata
                .get("language_info")
                .and_then(|l| l.get("name"))
                .and_then(|v| v.as_str())
        })
}
