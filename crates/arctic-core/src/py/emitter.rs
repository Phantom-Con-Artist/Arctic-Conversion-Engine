use crate::ir::{CellType, ConvertOptions, Diagnostic, EngineResult, MetadataPolicy, NotebookIR};
use crate::normalize::apply_line_endings;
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

    if options.metadata_policy == MetadataPolicy::All {
        if let Some(fm) = emit_frontmatter(&notebook.metadata) {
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
            &cell.metadata,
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
