use crate::ir::{
    CellSummary, CellType, ConvertOptions, Diagnostic, EngineResult, InputFormat, MetadataPolicy,
    NotebookIR, NotebookSummary, RoundtripReport, Severity,
};
use crate::normalize::normalize_input;
use crate::py::magic::{is_cell_magic, is_line_magic_or_shell};
use crate::{ipynb_to_py, parse_ipynb, parse_py, py_to_ipynb, EngineError};

/// Heuristic format detector for drag-and-drop / clipboard paste in host apps.
pub fn detect_format(input: &str) -> InputFormat {
    let (normalized, _) = normalize_input(input);
    let trimmed = normalized.trim_start();
    if trimmed.starts_with('{') {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
            if val.get("cells").is_some()
                || val.get("nbformat").is_some()
                || val.get("worksheets").is_some()
            {
                return InputFormat::Ipynb;
            }
        }
    }
    InputFormat::Py
}

/// Summarize a parsed `NotebookIR` for UI outlines, cell counts, and validation panels.
pub fn summarize_notebook(nb: &NotebookIR) -> NotebookSummary {
    let mut code_cells = 0usize;
    let mut markdown_cells = 0usize;
    let mut raw_cells = 0usize;
    let mut cells_with_outputs = 0usize;
    let mut cells_with_attachments = 0usize;
    let mut has_magics = false;
    let mut cells = Vec::with_capacity(nb.cells.len());

    for (index, cell) in nb.cells.iter().enumerate() {
        match cell.cell_type {
            CellType::Code => {
                code_cells += 1;
                if !has_magics
                    && (is_cell_magic(&cell.source)
                        || cell.source.lines().any(is_line_magic_or_shell))
                {
                    has_magics = true;
                }
            }
            CellType::Markdown => markdown_cells += 1,
            CellType::Raw => raw_cells += 1,
        }

        let has_outputs = cell
            .outputs
            .as_ref()
            .map(|o| !o.is_empty())
            .unwrap_or(false);
        if has_outputs {
            cells_with_outputs += 1;
        }

        let has_attachments = cell
            .attachments
            .as_ref()
            .map(|a| !a.is_empty())
            .unwrap_or(false);
        if has_attachments {
            cells_with_attachments += 1;
        }

        let tags: Vec<String> = cell
            .metadata
            .get("tags")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();

        let line_count = if cell.source.is_empty() {
            0
        } else {
            cell.source.split('\n').count()
        };

        cells.push(CellSummary {
            index,
            id: cell.id.clone(),
            cell_type: cell.cell_type,
            line_count,
            char_count: cell.source.chars().count(),
            has_outputs,
            has_attachments,
            tags,
        });
    }

    let kernelspec_name = nb
        .metadata
        .get("kernelspec")
        .and_then(|k| k.get("name"))
        .and_then(|v| v.as_str())
        .map(str::to_string);

    let language = nb
        .metadata
        .get("kernelspec")
        .and_then(|k| k.get("language"))
        .and_then(|v| v.as_str())
        .or_else(|| {
            nb.metadata
                .get("language_info")
                .and_then(|l| l.get("name"))
                .and_then(|v| v.as_str())
        })
        .map(str::to_string);

    NotebookSummary {
        nbformat: nb.nbformat,
        nbformat_minor: nb.nbformat_minor,
        total_cells: nb.cells.len(),
        code_cells,
        markdown_cells,
        raw_cells,
        cells_with_outputs,
        cells_with_attachments,
        has_magics,
        kernelspec_name,
        language,
        cells,
    }
}

pub fn inspect_ipynb(
    ipynb_json: &str,
    options: &ConvertOptions,
) -> Result<EngineResult<NotebookSummary>, EngineError> {
    let parsed = parse_ipynb(ipynb_json, options)?;
    let summary = summarize_notebook(&parsed.value);
    Ok(EngineResult::with_diagnostics(summary, parsed.diagnostics))
}

pub fn inspect_py(
    py_source: &str,
    options: &ConvertOptions,
) -> Result<EngineResult<NotebookSummary>, EngineError> {
    let parsed = parse_py(py_source, options)?;
    let summary = summarize_notebook(&parsed.value);
    Ok(EngineResult::with_diagnostics(summary, parsed.diagnostics))
}

pub fn verify_roundtrip(
    ipynb_json: &str,
    options: &ConvertOptions,
) -> Result<EngineResult<RoundtripReport>, EngineError> {
    let orig = parse_ipynb(ipynb_json, options)?;
    let py = ipynb_to_py(ipynb_json, options)?;
    let back = py_to_ipynb(&py.value, options)?;
    let rt = parse_ipynb(&back.value, options)?;

    let mut diagnostics = orig.diagnostics;
    diagnostics.extend(py.diagnostics);
    diagnostics.extend(back.diagnostics);
    diagnostics.extend(rt.diagnostics);

    let with_metadata = options.metadata_policy == MetadataPolicy::All;
    let same_head = !with_metadata || orig.value.metadata == rt.value.metadata;
    if !same_head {
        diagnostics.push(Diagnostic {
            severity: Severity::Warning,
            code: "METADATA_DRIFT".to_string(),
            message: "The notebook's own metadata does not come back the same.".to_string(),
            line: None,
            cell_index: None,
        });
    }
    let mut drifted_cells = Vec::new();
    let max_len = orig.value.cells.len().max(rt.value.cells.len());
    for i in 0..max_len {
        match (orig.value.cells.get(i), rt.value.cells.get(i)) {
            (Some(a), Some(b))
                if a.id == b.id
                    && a.cell_type == b.cell_type
                    && a.source == b.source
                    && (!with_metadata || a.metadata == b.metadata) => {}
            _ => drifted_cells.push(i),
        }
    }

    let ok = same_head && drifted_cells.is_empty() && orig.value.cells.len() == rt.value.cells.len();
    Ok(EngineResult::with_diagnostics(
        RoundtripReport {
            ok,
            checked_cells: orig.value.cells.len(),
            drifted_cells,
        },
        diagnostics,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_ipynb_and_py_formats() {
        assert_eq!(
            detect_format(r#"{"nbformat": 4, "nbformat_minor": 5, "cells": [], "metadata": {}}"#),
            InputFormat::Ipynb
        );
        assert_eq!(detect_format("# %%\nprint('hi')"), InputFormat::Py);
        assert_eq!(detect_format("{\"just\": \"a python dict\"}"), InputFormat::Py);
    }
}
