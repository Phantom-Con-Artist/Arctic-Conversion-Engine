use arctic_core::{ConvertOptions, EngineError, NotebookIR};
use serde::Serialize;
use wasm_bindgen::prelude::*;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ValidationResult {
    valid: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error_code: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error_message: Option<String>,
    diagnostics: Vec<arctic_core::Diagnostic>,
}

fn to_js_error(err: EngineError) -> JsError {
    JsError::new(&format!("[{}] {}", err.code(), err))
}

fn parse_options(options: JsValue) -> Result<ConvertOptions, JsError> {
    if options.is_undefined() || options.is_null() {
        Ok(ConvertOptions::default())
    } else {
        serde_wasm_bindgen::from_value(options)
            .map_err(|e| JsError::new(&format!("[INVALID_OPTIONS] {e}")))
    }
}

fn to_js_value<T: Serialize>(value: &T) -> Result<JsValue, JsError> {
    let serializer = serde_wasm_bindgen::Serializer::json_compatible();
    value
        .serialize(&serializer)
        .map_err(|e| JsError::new(&format!("[SERIALIZE_JS_ERROR] {e}")))
}

#[wasm_bindgen]
pub fn version() -> String {
    arctic_core::version().to_string()
}

#[wasm_bindgen(js_name = detectFormat)]
pub fn detect_format(input: &str) -> Result<JsValue, JsError> {
    to_js_value(&arctic_core::detect_format(input))
}

#[wasm_bindgen(js_name = validateIpynb)]
pub fn validate_ipynb(ipynb_json: &str, options: JsValue) -> Result<JsValue, JsError> {
    let opts = parse_options(options)?;
    let report = match arctic_core::parse_ipynb(ipynb_json, &opts) {
        Ok(res) => ValidationResult {
            valid: true,
            error_code: None,
            error_message: None,
            diagnostics: res.diagnostics,
        },
        Err(err) => ValidationResult {
            valid: false,
            error_code: Some(err.code()),
            error_message: Some(err.to_string()),
            diagnostics: Vec::new(),
        },
    };
    to_js_value(&report)
}

#[wasm_bindgen(js_name = inspectIpynb)]
pub fn inspect_ipynb(ipynb_json: &str, options: JsValue) -> Result<JsValue, JsError> {
    let opts = parse_options(options)?;
    let res = arctic_core::inspect_ipynb(ipynb_json, &opts).map_err(to_js_error)?;
    to_js_value(&res)
}

#[wasm_bindgen(js_name = inspectPy)]
pub fn inspect_py(py_source: &str, options: JsValue) -> Result<JsValue, JsError> {
    let opts = parse_options(options)?;
    let res = arctic_core::inspect_py(py_source, &opts).map_err(to_js_error)?;
    to_js_value(&res)
}

#[wasm_bindgen(js_name = verifyRoundtrip)]
pub fn verify_roundtrip(ipynb_json: &str, options: JsValue) -> Result<JsValue, JsError> {
    let opts = parse_options(options)?;
    let res = arctic_core::verify_roundtrip(ipynb_json, &opts).map_err(to_js_error)?;
    to_js_value(&res)
}

#[wasm_bindgen(js_name = parseIpynb)]
pub fn parse_ipynb(ipynb_json: &str, options: JsValue) -> Result<JsValue, JsError> {
    let opts = parse_options(options)?;
    let res = arctic_core::parse_ipynb(ipynb_json, &opts).map_err(to_js_error)?;
    to_js_value(&res)
}

#[wasm_bindgen(js_name = parsePy)]
pub fn parse_py(py_source: &str, options: JsValue) -> Result<JsValue, JsError> {
    let opts = parse_options(options)?;
    let res = arctic_core::parse_py(py_source, &opts).map_err(to_js_error)?;
    to_js_value(&res)
}

#[wasm_bindgen(js_name = emitPy)]
pub fn emit_py(notebook: JsValue, options: JsValue) -> Result<JsValue, JsError> {
    let opts = parse_options(options)?;
    let nb: NotebookIR = serde_wasm_bindgen::from_value(notebook)
        .map_err(|e| JsError::new(&format!("[INVALID_IR] {e}")))?;
    let res = arctic_core::emit_py(&nb, &opts).map_err(to_js_error)?;
    to_js_value(&res)
}

#[wasm_bindgen(js_name = emitIpynb)]
pub fn emit_ipynb(notebook: JsValue, options: JsValue) -> Result<JsValue, JsError> {
    let opts = parse_options(options)?;
    let nb: NotebookIR = serde_wasm_bindgen::from_value(notebook)
        .map_err(|e| JsError::new(&format!("[INVALID_IR] {e}")))?;
    let res = arctic_core::emit_ipynb(&nb, &opts).map_err(to_js_error)?;
    to_js_value(&res)
}

#[wasm_bindgen(js_name = ipynbToPy)]
pub fn ipynb_to_py(ipynb_json: &str, options: JsValue) -> Result<JsValue, JsError> {
    let opts = parse_options(options)?;
    let res = arctic_core::ipynb_to_py(ipynb_json, &opts).map_err(to_js_error)?;
    to_js_value(&res)
}

#[wasm_bindgen(js_name = pyToIpynb)]
pub fn py_to_ipynb(py_source: &str, options: JsValue) -> Result<JsValue, JsError> {
    let opts = parse_options(options)?;
    let res = arctic_core::py_to_ipynb(py_source, &opts).map_err(to_js_error)?;
    to_js_value(&res)
}

#[wasm_bindgen(js_name = mergePyIntoIpynb)]
pub fn merge_py_into_ipynb(
    py_source: &str,
    existing_ipynb_json: &str,
    options: JsValue,
) -> Result<JsValue, JsError> {
    let opts = parse_options(options)?;
    let res = arctic_core::merge_py_into_ipynb(py_source, existing_ipynb_json, &opts)
        .map_err(to_js_error)?;
    to_js_value(&res)
}
