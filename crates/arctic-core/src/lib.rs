pub mod id;
pub mod inspect;
pub mod ipynb_bridge;
pub mod ir;
pub mod merge;
pub mod normalize;
pub mod py;

pub use ir::{
    CellIR, CellSummary, CellType, ConvertOptions, Diagnostic, EngineResult, InputFormat,
    LineEndingPolicy, MagicPolicy, MetadataPolicy, NotebookIR, NotebookSummary, RoundtripReport,
    Severity,
};
use thiserror::Error;

pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("failed to parse or serialize ipynb: {0}")]
    Nbformat(#[from] nbformat::NotebookError),
    #[error("failed to upgrade notebook format: {0}")]
    NbformatUpgrade(String),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("YAML serialization error: {0}")]
    Yaml(#[from] serde_yaml_ng::Error),
    #[error("invalid or duplicate cell ID: '{0}'")]
    InvalidCellId(String),
}

impl EngineError {
    /// Stable, machine-readable error code for host UIs (Electron, CLI, Web).
    pub fn code(&self) -> &'static str {
        match self {
            EngineError::Nbformat(nbformat::NotebookError::UnsupportedVersion(_, _)) => {
                "UNSUPPORTED_NBFORMAT_VERSION"
            }
            EngineError::Nbformat(nbformat::NotebookError::JsonError(_)) => "INVALID_IPYNB_JSON",
            EngineError::Nbformat(nbformat::NotebookError::ValidationError(_)) => {
                "NBFORMAT_VALIDATION_ERROR"
            }
            EngineError::NbformatUpgrade(_) => "NBFORMAT_UPGRADE_FAILED",
            EngineError::Json(_) => "JSON_SERIALIZATION_ERROR",
            EngineError::Yaml(_) => "YAML_SERIALIZATION_ERROR",
            EngineError::InvalidCellId(_) => "INVALID_CELL_ID",
        }
    }
}

pub fn version() -> &'static str {
    ENGINE_VERSION
}

pub fn detect_format(input: &str) -> InputFormat {
    inspect::detect_format(input)
}

pub fn parse_ipynb(
    ipynb_json: &str,
    options: &ConvertOptions,
) -> Result<EngineResult<NotebookIR>, EngineError> {
    ipynb_bridge::parse_ipynb(ipynb_json, options)
}

pub fn emit_ipynb(
    notebook: &NotebookIR,
    options: &ConvertOptions,
) -> Result<EngineResult<String>, EngineError> {
    ipynb_bridge::emit_ipynb(notebook, options)
}

pub fn parse_py(
    py_source: &str,
    options: &ConvertOptions,
) -> Result<EngineResult<NotebookIR>, EngineError> {
    py::parser::parse_py(py_source, options)
}

pub fn emit_py(
    notebook: &NotebookIR,
    options: &ConvertOptions,
) -> Result<EngineResult<String>, EngineError> {
    py::emitter::emit_py(notebook, options)
}

pub fn ipynb_to_py(
    ipynb_json: &str,
    options: &ConvertOptions,
) -> Result<EngineResult<String>, EngineError> {
    let parsed = parse_ipynb(ipynb_json, options)?;
    let mut emitted = emit_py(&parsed.value, options)?;
    let mut diagnostics = parsed.diagnostics;
    diagnostics.append(&mut emitted.diagnostics);
    Ok(EngineResult::with_diagnostics(emitted.value, diagnostics))
}

pub fn py_to_ipynb(
    py_source: &str,
    options: &ConvertOptions,
) -> Result<EngineResult<String>, EngineError> {
    let parsed = parse_py(py_source, options)?;
    let mut emitted = emit_ipynb(&parsed.value, options)?;
    let mut diagnostics = parsed.diagnostics;
    diagnostics.append(&mut emitted.diagnostics);
    Ok(EngineResult::with_diagnostics(emitted.value, diagnostics))
}

pub fn merge_py_into_ipynb(
    py_source: &str,
    existing_ipynb_json: &str,
    options: &ConvertOptions,
) -> Result<EngineResult<String>, EngineError> {
    merge::merge_py_into_ipynb(py_source, existing_ipynb_json, options)
}

pub fn inspect_ipynb(
    ipynb_json: &str,
    options: &ConvertOptions,
) -> Result<EngineResult<NotebookSummary>, EngineError> {
    inspect::inspect_ipynb(ipynb_json, options)
}

pub fn inspect_py(
    py_source: &str,
    options: &ConvertOptions,
) -> Result<EngineResult<NotebookSummary>, EngineError> {
    inspect::inspect_py(py_source, options)
}

pub fn verify_roundtrip(
    ipynb_json: &str,
    options: &ConvertOptions,
) -> Result<EngineResult<RoundtripReport>, EngineError> {
    inspect::verify_roundtrip(ipynb_json, options)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_notebook_ir_is_nbformat_4_5() {
        let nb = NotebookIR::default();
        assert_eq!(nb.nbformat, 4);
        assert_eq!(nb.nbformat_minor, 5);
        assert!(nb.cells.is_empty());
    }
}
