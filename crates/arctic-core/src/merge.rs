use std::collections::{HashMap, HashSet, VecDeque};

use crate::id::fnv1a_64;
use crate::ir::{CellType, ConvertOptions, Diagnostic, MetadataPolicy, EngineResult, NotebookIR, Severity};
use crate::py::parser::parse_py_noting_ids;
use crate::{emit_ipynb, parse_ipynb, EngineError};

/// Merge an edited `.py` script into an existing `.ipynb` notebook, preserving
/// cell execution outputs, execution counts, markdown attachments, and notebook metadata.
///
/// Matching strategy:
/// 1. Pass 1: Match by exact `cell.id` (unique per notebook).
/// 2. Pass 2: For unmatched cells, fall back to exact `(cell_type, source_hash)` match
///    in FIFO order so each old cell is consumed at most once.
pub fn merge_py_into_ipynb(
    py_source: &str,
    existing_ipynb_json: &str,
    options: &ConvertOptions,
) -> Result<EngineResult<String>, EngineError> {
    let mut written_ids = HashSet::new();
    let parsed_py = parse_py_noting_ids(py_source, options, &mut written_ids)?;
    let parsed_old = parse_ipynb(existing_ipynb_json, options)?;

    let mut diagnostics = parsed_py.diagnostics;
    diagnostics.extend(parsed_old.diagnostics);

    let merged_ir = merge_notebooks(
        parsed_py.value,
        parsed_old.value,
        options,
        &written_ids,
        &mut diagnostics,
    );

    let mut emitted = emit_ipynb(&merged_ir, options)?;
    diagnostics.append(&mut emitted.diagnostics);

    Ok(EngineResult::with_diagnostics(emitted.value, diagnostics))
}

pub fn merge_notebooks(
    mut new_nb: NotebookIR,
    old_nb: NotebookIR,
    options: &ConvertOptions,
    written_ids: &HashSet<String>,
    diagnostics: &mut Vec<Diagnostic>,
) -> NotebookIR {
    // Preserve existing notebook-level metadata if the `.py` file omitted frontmatter.
    if new_nb.metadata.is_empty() && !old_nb.metadata.is_empty() {
        new_nb.metadata = old_nb.metadata;
    }

    let mut old_consumed = vec![false; old_nb.cells.len()];

    // Build lookup by cell ID.
    let mut id_to_old_idx: HashMap<&str, usize> = HashMap::with_capacity(old_nb.cells.len());
    for (idx, cell) in old_nb.cells.iter().enumerate() {
        id_to_old_idx.insert(cell.id.as_str(), idx);
    }

    // Build FIFO lookup by (cell_type, source_hash).
    let mut hash_to_old_indices: HashMap<(u8, u64), VecDeque<usize>> = HashMap::new();
    for (idx, cell) in old_nb.cells.iter().enumerate() {
        let key = cell_content_key(cell.cell_type, &cell.source);
        hash_to_old_indices.entry(key).or_default().push_back(idx);
    }

    // Track which new cells matched in Pass 1.
    let mut matched_old_for_new: Vec<Option<usize>> = vec![None; new_nb.cells.len()];

    // Pass 1: Exact ID match.
    for (new_idx, cell) in new_nb.cells.iter().enumerate() {
        if let Some(&old_idx) = id_to_old_idx.get(cell.id.as_str()) {
            if !old_consumed[old_idx] {
                old_consumed[old_idx] = true;
                matched_old_for_new[new_idx] = Some(old_idx);
            }
        }
    }

    // Pass 2: Content hash fallback for unmatched cells.
    for (new_idx, cell) in new_nb.cells.iter().enumerate() {
        if matched_old_for_new[new_idx].is_some() {
            continue;
        }
        let key = cell_content_key(cell.cell_type, &cell.source);
        if let Some(queue) = hash_to_old_indices.get_mut(&key) {
            while let Some(candidate_idx) = queue.pop_front() {
                if !old_consumed[candidate_idx] {
                    old_consumed[candidate_idx] = true;
                    matched_old_for_new[new_idx] = Some(candidate_idx);
                    break;
                }
            }
        }
    }

    let mut preserved_count = 0usize;
    for (new_idx, cell) in new_nb.cells.iter_mut().enumerate() {
        if let Some(old_idx) = matched_old_for_new[new_idx] {
            let old_cell = &old_nb.cells[old_idx];
            if cell.cell_type == old_cell.cell_type {
                match cell.cell_type {
                    CellType::Code => {
                        let source_changed = cell.source != old_cell.source;
                        if options.clear_outputs_on_change && source_changed {
                            cell.outputs = Some(Vec::new());
                            cell.execution_count = None;
                        } else {
                            cell.outputs = old_cell.outputs.clone();
                            cell.execution_count = old_cell.execution_count;
                            preserved_count += 1;
                        }
                    }
                    CellType::Markdown | CellType::Raw => {
                        if old_cell.attachments.is_some() {
                            cell.attachments = old_cell.attachments.clone();
                        }
                        if cell.attachments.is_some() {
                            preserved_count += 1;
                        }
                    }
                }
                // A header with an id says all there is to say about the cell, except what
                // the host keeps for itself. Any other header may just be silent.
                if options.metadata_policy == MetadataPolicy::All && written_ids.contains(&cell.id) {
                    for key in &options.preserve_metadata_keys {
                        if let (false, Some(v)) = (cell.metadata.contains_key(key), old_cell.metadata.get(key)) {
                            cell.metadata.insert(key.clone(), v.clone());
                        }
                    }
                } else if cell.metadata.is_empty() && !old_cell.metadata.is_empty() {
                    cell.metadata = old_cell.metadata.clone();
                }
            }
        }
    }

    if preserved_count > 0 {
        diagnostics.push(Diagnostic {
            severity: Severity::Info,
            code: "MERGED_EXISTING_STATE".to_string(),
            message: format!(
                "Preserved outputs/attachments from {preserved_count} matched cell(s)."
            ),
            line: None,
            cell_index: None,
        });
    }

    new_nb
}

fn cell_content_key(cell_type: CellType, source: &str) -> (u8, u64) {
    let tag = match cell_type {
        CellType::Code => 0,
        CellType::Markdown => 1,
        CellType::Raw => 2,
    };
    (tag, fnv1a_64(source.as_bytes()))
}
