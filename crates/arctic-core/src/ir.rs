use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Canonical Intermediate Representation (IR) of a Jupyter Notebook (nbformat v4.x).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotebookIR {
    pub nbformat: u32,
    pub nbformat_minor: u32,
    #[serde(default)]
    pub metadata: Map<String, Value>,
    #[serde(default)]
    pub cells: Vec<CellIR>,
}

impl Default for NotebookIR {
    fn default() -> Self {
        Self {
            nbformat: 4,
            nbformat_minor: 5,
            metadata: Map::new(),
            cells: Vec::new(),
        }
    }
}

/// Supported Jupyter cell types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CellType {
    Code,
    Markdown,
    Raw,
}

/// Canonical representation of a single notebook cell.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CellIR {
    pub id: String,
    pub cell_type: CellType,
    /// Normalized LF source string.
    pub source: String,
    #[serde(default)]
    pub metadata: Map<String, Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub execution_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outputs: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Map<String, Value>>,
}

/// Severity level for non-fatal conversion diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Info,
    Warning,
    Error,
}

/// Structured diagnostic emitted during parsing, emitting, or merging.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cell_index: Option<usize>,
}

/// Standard return envelope for all engine operations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineResult<T> {
    pub value: T,
    pub diagnostics: Vec<Diagnostic>,
}

impl<T> EngineResult<T> {
    pub fn ok(value: T) -> Self {
        Self {
            value,
            diagnostics: Vec::new(),
        }
    }

    pub fn with_diagnostics(value: T, diagnostics: Vec<Diagnostic>) -> Self {
        Self { value, diagnostics }
    }
}

/// Policy for handling IPython magics (`%`, `%%`, `!`, `?`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MagicPolicy {
    /// Comment out magics in `.py` so scripts stay valid Python and reverse cleanly.
    #[default]
    Comment,
    /// Keep magics verbatim.
    Preserve,
    /// Strip magic lines during export.
    Strip,
    /// Rewrite magics into `get_ipython()` calls.
    Ipython,
}

/// Policy for serializing notebook and cell metadata in `.py`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MetadataPolicy {
    /// Preserve full notebook YAML header and cell metadata for lossless round-tripping.
    #[default]
    All,
    /// Only emit essential cell metadata (id, tags, name).
    Minimal,
    /// Omit metadata headers for clean plain scripts.
    None,
}

/// Output line ending preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LineEndingPolicy {
    #[default]
    Lf,
    Crlf,
    Auto,
}

/// Configuration options shared across all conversion entry points.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConvertOptions {
    pub magic_policy: MagicPolicy,
    pub metadata_policy: MetadataPolicy,
    pub line_endings: LineEndingPolicy,
    pub generate_missing_ids: bool,
    /// When merging `.py` into an existing `.ipynb`, clear `outputs` and `execution_count`
    /// for code cells whose source text changed. Defaults to `false`.
    pub clear_outputs_on_change: bool,
    /// Cell metadata keys the host owns. They are not expected in the `.py`, so a merge
    /// takes them from the existing notebook.
    pub preserve_metadata_keys: Vec<String>,
    /// Write attachments (pasted images) into the cell header, so a `.py` alone can give
    /// them back. Off by default: they make long lines.
    pub embed_attachments: bool,
}

impl Default for ConvertOptions {
    fn default() -> Self {
        Self {
            magic_policy: MagicPolicy::default(),
            metadata_policy: MetadataPolicy::default(),
            line_endings: LineEndingPolicy::default(),
            generate_missing_ids: true,
            clear_outputs_on_change: false,
            preserve_metadata_keys: Vec::new(),
            embed_attachments: false,
        }
    }
}

/// Auto-detected input format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InputFormat {
    Ipynb,
    Py,
}

/// Lightweight per-cell metadata summary for UI outlines, inspectors, and validation panels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CellSummary {
    pub index: usize,
    pub id: String,
    pub cell_type: CellType,
    pub line_count: usize,
    pub char_count: usize,
    pub has_outputs: bool,
    pub has_attachments: bool,
    pub tags: Vec<String>,
}

/// High-level inspection summary of a notebook or script.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotebookSummary {
    pub nbformat: u32,
    pub nbformat_minor: u32,
    pub total_cells: usize,
    pub code_cells: usize,
    pub markdown_cells: usize,
    pub raw_cells: usize,
    pub cells_with_outputs: usize,
    pub cells_with_attachments: usize,
    pub has_magics: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kernelspec_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    pub cells: Vec<CellSummary>,
}

/// Result of a strict `.ipynb -> .py -> .ipynb` round-trip verification check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoundtripReport {
    pub ok: bool,
    pub checked_cells: usize,
    pub drifted_cells: Vec<usize>,
}
