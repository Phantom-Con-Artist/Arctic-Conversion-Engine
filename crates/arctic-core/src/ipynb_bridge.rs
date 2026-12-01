use std::collections::HashSet;

use nbformat::v4::{Cell as NbCell, CellId, CellMetadata, Metadata as NbMetadata, Notebook as NbV4, Output};
use serde_json::{Map, Value};

use crate::id::{generate_deterministic_id, is_valid_cell_id};
use crate::ir::{CellIR, CellType, ConvertOptions, Diagnostic, EngineResult, NotebookIR, Severity};
use crate::normalize::{lines_to_source, normalize_input, source_to_lines};
use crate::EngineError;

/// Parse an `.ipynb` JSON string into `NotebookIR` using the `nbformat` crate.
/// Automatically upgrades legacy v4.0–4.4 and v3 notebooks, surfaces v4.5 quirks as diagnostics,
/// and falls back to per-output sanitization if a notebook contains non-standard/corrupt outputs.
pub fn parse_ipynb(
    ipynb_json: &str,
    _options: &ConvertOptions,
) -> Result<EngineResult<NotebookIR>, EngineError> {
    let (cleaned, _) = normalize_input(ipynb_json);
    let mut diagnostics = Vec::new();

    let parsed = match nbformat::parse_notebook(&cleaned) {
        Ok(nb) => nb,
        Err(orig_err) => {
            if let Some((sanitized_json, mut sanitize_diags)) =
                try_sanitize_corrupt_outputs(&cleaned)
            {
                match nbformat::parse_notebook(&sanitized_json) {
                    Ok(nb) => {
                        diagnostics.append(&mut sanitize_diags);
                        nb
                    }
                    Err(_) => return Err(EngineError::Nbformat(orig_err)),
                }
            } else {
                return Err(EngineError::Nbformat(orig_err));
            }
        }
    };

    let mut missing_id_indices: HashSet<usize> = HashSet::new();

    let v4_nb: NbV4 = match parsed {
        nbformat::Notebook::V4(nb) => nb,
        nbformat::Notebook::V4QuirksMode(quirks) => {
            for q in quirks.quirks() {
                if let nbformat::Quirk::MissingCellId { cell_index } = q {
                    missing_id_indices.insert(*cell_index);
                }
                diagnostics.push(Diagnostic {
                    severity: Severity::Warning,
                    code: "NBFORMAT_V45_QUIRK".to_string(),
                    message: format!("Repaired nbformat v4.5 quirk: {q:?}"),
                    line: None,
                    cell_index: None,
                });
            }
            quirks.repair()
        }
        nbformat::Notebook::Legacy(legacy_nb) => {
            for (idx, cell) in legacy_nb.cells.iter().enumerate() {
                let has_id = match cell {
                    nbformat::legacy::Cell::Code { id, .. }
                    | nbformat::legacy::Cell::Markdown { id, .. }
                    | nbformat::legacy::Cell::Raw { id, .. } => id.is_some(),
                };
                if !has_id {
                    missing_id_indices.insert(idx);
                }
            }
            diagnostics.push(Diagnostic {
                severity: Severity::Info,
                code: "UPGRADED_LEGACY_V4".to_string(),
                message: format!(
                    "Upgraded notebook from nbformat {}.{} to 4.5",
                    legacy_nb.nbformat, legacy_nb.nbformat_minor
                ),
                line: None,
                cell_index: None,
            });
            nbformat::upgrade_legacy_notebook(legacy_nb)
                .map_err(|e| EngineError::NbformatUpgrade(e.to_string()))?
        }
        nbformat::Notebook::V3(v3_nb) => {
            // nbformat v3 never had cell IDs; mark all cells for deterministic ID generation.
            let upgraded = nbformat::upgrade_v3_notebook(v3_nb)
                .map_err(|e| EngineError::NbformatUpgrade(e.to_string()))?;
            for idx in 0..upgraded.cells.len() {
                missing_id_indices.insert(idx);
            }
            diagnostics.push(Diagnostic {
                severity: Severity::Info,
                code: "UPGRADED_V3".to_string(),
                message: "Upgraded notebook from nbformat v3 to 4.5".to_string(),
                line: None,
                cell_index: None,
            });
            upgraded
        }
        other => {
            return Err(EngineError::NbformatUpgrade(format!(
                "Unsupported nbformat variant: {other:?}"
            )));
        }
    };

    let metadata = match serde_json::to_value(&v4_nb.metadata)? {
        Value::Object(map) => map,
        _ => Map::new(),
    };

    let mut used_ids: HashSet<String> = HashSet::new();
    for (idx, cell) in v4_nb.cells.iter().enumerate() {
        if !missing_id_indices.contains(&idx) {
            used_ids.insert(cell.id().as_str().to_string());
        }
    }

    let mut cells = Vec::with_capacity(v4_nb.cells.len());
    for (idx, cell) in v4_nb.cells.into_iter().enumerate() {
        let mut cell_ir = match cell {
            NbCell::Code {
                id,
                metadata,
                execution_count,
                source,
                outputs,
            } => {
                let meta_map = match serde_json::to_value(&metadata)? {
                    Value::Object(map) => map,
                    _ => Map::new(),
                };
                let out_vals: Vec<Value> = outputs
                    .into_iter()
                    .map(serde_json::to_value)
                    .collect::<Result<Vec<_>, _>>()?;
                CellIR {
                    id: id.as_str().to_string(),
                    cell_type: CellType::Code,
                    source: lines_to_source(&source),
                    metadata: meta_map,
                    execution_count: execution_count.and_then(|c| u64::try_from(c).ok()),
                    outputs: Some(out_vals),
                    attachments: None,
                }
            }
            NbCell::Markdown {
                id,
                metadata,
                source,
                attachments,
            } => {
                let meta_map = match serde_json::to_value(&metadata)? {
                    Value::Object(map) => map,
                    _ => Map::new(),
                };
                let att_map = attachments.and_then(|v| match v {
                    Value::Object(map) => Some(map),
                    _ => None,
                });
                CellIR {
                    id: id.as_str().to_string(),
                    cell_type: CellType::Markdown,
                    source: lines_to_source(&source),
                    metadata: meta_map,
                    execution_count: None,
                    outputs: None,
                    attachments: att_map,
                }
            }
            NbCell::Raw {
                id,
                metadata,
                source,
            } => {
                let meta_map = match serde_json::to_value(&metadata)? {
                    Value::Object(map) => map,
                    _ => Map::new(),
                };
                CellIR {
                    id: id.as_str().to_string(),
                    cell_type: CellType::Raw,
                    source: lines_to_source(&source),
                    metadata: meta_map,
                    execution_count: None,
                    outputs: None,
                    attachments: None,
                }
            }
        };
        if missing_id_indices.contains(&idx) {
            let ct_str = match cell_ir.cell_type {
                CellType::Code => "code",
                CellType::Markdown => "markdown",
                CellType::Raw => "raw",
            };
            cell_ir.id = generate_deterministic_id(idx, ct_str, &cell_ir.source, &mut used_ids);
        }
        cells.push(cell_ir);
    }

    Ok(EngineResult::with_diagnostics(
        NotebookIR {
            nbformat: 4,
            nbformat_minor: 5,
            metadata,
            cells,
        },
        diagnostics,
    ))
}

/// Serialize a `NotebookIR` to canonical nbformat 4.5 JSON using `nbformat::serialize_notebook`.
pub fn emit_ipynb(
    notebook: &NotebookIR,
    options: &ConvertOptions,
) -> Result<EngineResult<String>, EngineError> {
    let mut diagnostics = Vec::new();
    let mut used_ids: HashSet<String> = HashSet::new();

    let nb_metadata: NbMetadata = if notebook.metadata.is_empty() {
        NbMetadata::default()
    } else {
        serde_json::from_value(Value::Object(notebook.metadata.clone()))?
    };

    let mut nb_cells = Vec::with_capacity(notebook.cells.len());
    for (idx, cell) in notebook.cells.iter().enumerate() {
        let cell_type_str = match cell.cell_type {
            CellType::Code => "code",
            CellType::Markdown => "markdown",
            CellType::Raw => "raw",
        };

        let final_id = if is_valid_cell_id(&cell.id) && used_ids.insert(cell.id.clone()) {
            cell.id.clone()
        } else if options.generate_missing_ids {
            let generated =
                generate_deterministic_id(idx, cell_type_str, &cell.source, &mut used_ids);
            diagnostics.push(Diagnostic {
                severity: Severity::Warning,
                code: "AUTO_GENERATED_ID".to_string(),
                message: format!(
                    "Replaced missing, invalid, or duplicate cell ID '{}' with '{}'",
                    cell.id, generated
                ),
                line: None,
                cell_index: Some(idx),
            });
            generated
        } else {
            return Err(EngineError::InvalidCellId(cell.id.clone()));
        };

        let cell_id = CellId::new(&final_id)
            .map_err(|_| EngineError::InvalidCellId(final_id.clone()))?;

        let cell_metadata: CellMetadata = if cell.metadata.is_empty() {
            CellMetadata::default()
        } else {
            serde_json::from_value(Value::Object(cell.metadata.clone()))?
        };

        let source_lines = source_to_lines(&cell.source);

        let nb_cell = match cell.cell_type {
            CellType::Code => {
                let mut outputs: Vec<Output> = Vec::new();
                if let Some(raw_outputs) = &cell.outputs {
                    for out_val in raw_outputs {
                        match serde_json::from_value::<Output>(out_val.clone()) {
                            Ok(o) => outputs.push(o),
                            Err(err) => {
                                diagnostics.push(Diagnostic {
                                    severity: Severity::Warning,
                                    code: "DROPPED_INVALID_OUTPUT".to_string(),
                                    message: format!("Skipped malformed cell output: {err}"),
                                    line: None,
                                    cell_index: Some(idx),
                                });
                            }
                        }
                    }
                }
                NbCell::Code {
                    id: cell_id,
                    metadata: cell_metadata,
                    execution_count: cell.execution_count.and_then(|c| i32::try_from(c).ok()),
                    source: source_lines,
                    outputs,
                }
            }
            CellType::Markdown => NbCell::Markdown {
                id: cell_id,
                metadata: cell_metadata,
                source: source_lines,
                attachments: cell
                    .attachments
                    .as_ref()
                    .map(|m| Value::Object(m.clone())),
            },
            CellType::Raw => NbCell::Raw {
                id: cell_id,
                metadata: cell_metadata,
                source: source_lines,
            },
        };
        nb_cells.push(nb_cell);
    }

    let v4 = NbV4 {
        metadata: nb_metadata,
        nbformat: 4,
        nbformat_minor: 5,
        cells: nb_cells,
    };

    let json = nbformat::serialize_notebook(&nbformat::Notebook::V4(v4))?;
    Ok(EngineResult::with_diagnostics(json, diagnostics))
}

/// If a valid JSON v4 notebook fails strict `nbformat` deserialization due to one or more
/// malformed/non-standard cell `outputs`, strip only the offending output entries and emit
/// structured `SANITIZED_INVALID_OUTPUT` warnings so the user's code/markdown is never lost.
fn try_sanitize_corrupt_outputs(json: &str) -> Option<(String, Vec<Diagnostic>)> {
    let mut root: Value = serde_json::from_str(json).ok()?;
    let nbformat_ver = root.get("nbformat")?.as_i64()?;
    if nbformat_ver != 4 {
        return None;
    }

    let cells = root.get_mut("cells")?.as_array_mut()?;
    let mut diagnostics = Vec::new();
    let mut modified = false;

    for (cell_index, cell) in cells.iter_mut().enumerate() {
        let Some(outputs) = cell.get_mut("outputs").and_then(|o| o.as_array_mut()) else {
            continue;
        };
        let mut valid_outputs = Vec::with_capacity(outputs.len());
        for (out_idx, out_val) in outputs.iter().enumerate() {
            if serde_json::from_value::<Output>(out_val.clone()).is_ok() {
                valid_outputs.push(out_val.clone());
            } else {
                modified = true;
                diagnostics.push(Diagnostic {
                    severity: Severity::Warning,
                    code: "SANITIZED_INVALID_OUTPUT".to_string(),
                    message: format!(
                        "Dropped malformed or non-standard output #{out_idx} in cell {cell_index} to preserve notebook."
                    ),
                    line: None,
                    cell_index: Some(cell_index),
                });
            }
        }
        if valid_outputs.len() != outputs.len() {
            *outputs = valid_outputs;
        }
    }

    if !modified {
        return None;
    }

    serde_json::to_string(&root).ok().map(|s| (s, diagnostics))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_v45_notebook() {
        let sample = r##"{
 "cells": [
  {
   "cell_type": "markdown",
   "id": "md-01",
   "metadata": {},
   "source": [
    "# Hello\n",
    "World"
   ]
  },
  {
   "cell_type": "code",
   "execution_count": 1,
   "id": "code-01",
   "metadata": {
    "tags": ["parameters"]
   },
   "outputs": [
    {
     "name": "stdout",
     "output_type": "stream",
     "text": ["hi\n"]
    }
   ],
   "source": [
    "print('hi')"
   ]
  }
 ],
 "metadata": {
  "kernelspec": {
   "display_name": "Python 3",
   "language": "python",
   "name": "python3"
  }
 },
 "nbformat": 4,
 "nbformat_minor": 5
}"##;

        let opts = ConvertOptions::default();
        let parsed = parse_ipynb(sample, &opts).expect("parse should succeed");
        assert!(parsed.diagnostics.is_empty());
        assert_eq!(parsed.value.cells.len(), 2);
        assert_eq!(parsed.value.cells[0].id, "md-01");
        assert_eq!(parsed.value.cells[0].source, "# Hello\nWorld");
        assert_eq!(parsed.value.cells[1].execution_count, Some(1));

        let emitted = emit_ipynb(&parsed.value, &opts).expect("emit should succeed");
        let reparsed = parse_ipynb(&emitted.value, &opts).expect("reparse should succeed");
        assert_eq!(parsed.value, reparsed.value);
    }

    #[test]
    fn upgrades_legacy_v44_with_diagnostic() {
        let legacy = r#"{
 "cells": [
  {
   "cell_type": "code",
   "execution_count": null,
   "metadata": {},
   "outputs": [],
   "source": ["x = 42"]
  }
 ],
 "metadata": {},
 "nbformat": 4,
 "nbformat_minor": 4
}"#;
        let parsed = parse_ipynb(legacy, &ConvertOptions::default()).expect("legacy upgrade");
        assert_eq!(parsed.value.nbformat_minor, 5);
        assert!(parsed.diagnostics.iter().any(|d| d.code == "UPGRADED_LEGACY_V4"));
        assert!(is_valid_cell_id(&parsed.value.cells[0].id));
    }
}
