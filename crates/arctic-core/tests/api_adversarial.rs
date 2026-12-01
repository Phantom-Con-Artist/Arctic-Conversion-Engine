use arctic_core::{
    detect_format, emit_ipynb, inspect_ipynb, inspect_py, ipynb_to_py, merge_py_into_ipynb,
    parse_ipynb, parse_py, verify_roundtrip, version, CellIR, CellType, ConvertOptions,
    InputFormat, NotebookIR,
};
use serde_json::{json, Map};

#[test]
fn error_codes_are_stable_on_adversarial_inputs() {
    let opts = ConvertOptions::default();

    // 1. Completely invalid / truncated JSON
    let err1 = parse_ipynb("{not valid json", &opts).unwrap_err();
    assert_eq!(err1.code(), "INVALID_IPYNB_JSON");

    // 2. Empty string as ipynb
    let err2 = parse_ipynb("", &opts).unwrap_err();
    assert_eq!(err2.code(), "INVALID_IPYNB_JSON");

    // 3. Valid JSON, but unsupported nbformat version (v99.0)
    let err3 = parse_ipynb(
        r#"{"nbformat": 99, "nbformat_minor": 0, "cells": [], "metadata": {}}"#,
        &opts,
    )
    .unwrap_err();
    assert_eq!(err3.code(), "UNSUPPORTED_NBFORMAT_VERSION");

    // 4. Valid JSON array / null / primitive (not a notebook object)
    let err4 = parse_ipynb("[1, 2, 3]", &opts).unwrap_err();
    assert_eq!(err4.code(), "UNSUPPORTED_NBFORMAT_VERSION");

    // 5. Strict ID mode rejects missing or invalid cell IDs in `.py` and `emit_ipynb`
    let strict_opts = ConvertOptions {
        generate_missing_ids: false,
        ..ConvertOptions::default()
    };
    let err5 = parse_py("# %%\nx = 1\n", &strict_opts).unwrap_err();
    assert_eq!(err5.code(), "INVALID_CELL_ID");

    let err6 = parse_py("# %% {\"id\": \"bad id with space\"}\nx = 1\n", &strict_opts).unwrap_err();
    assert_eq!(err6.code(), "INVALID_CELL_ID");

    let bad_nb = NotebookIR {
        nbformat: 4,
        nbformat_minor: 5,
        metadata: Map::new(),
        cells: vec![CellIR {
            id: "a".repeat(65), // exceeds nbformat 4.5 64-char limit
            cell_type: CellType::Code,
            source: "x = 1".into(),
            metadata: Map::new(),
            execution_count: None,
            outputs: Some(vec![]),
            attachments: None,
        }],
    };
    let err7 = emit_ipynb(&bad_nb, &strict_opts).unwrap_err();
    assert_eq!(err7.code(), "INVALID_CELL_ID");

    // 6. Duplicate cell IDs in strict mode
    let err8 = parse_py(
        "# %% {\"id\": \"dup\"}\na = 1\n\n# %% {\"id\": \"dup\"}\nb = 2\n",
        &strict_opts,
    )
    .unwrap_err();
    assert_eq!(err8.code(), "INVALID_CELL_ID");
}

#[test]
fn detect_format_handles_adversarial_inputs() {
    assert_eq!(detect_format(""), InputFormat::Py);
    assert_eq!(detect_format("   \n\t  "), InputFormat::Py);
    assert_eq!(detect_format("{\"a\": 1, \"b\": 2}"), InputFormat::Py);
    assert_eq!(detect_format("{broken json"), InputFormat::Py);
    assert_eq!(
        detect_format("\u{feff}  {\"nbformat\": 4, \"cells\": []}"),
        InputFormat::Ipynb
    );
    assert_eq!(
        detect_format("{\"worksheets\": [], \"nbformat\": 3}"),
        InputFormat::Ipynb
    );
}

#[test]
fn inspect_ipynb_and_inspect_py_return_accurate_summaries() {
    let nb_json = r##"{
 "cells": [
  {
   "attachments": {"a.png": {"image/png": "AAAA"}},
   "cell_type": "markdown",
   "id": "m1",
   "metadata": {"tags": ["intro", "pinned"]},
   "source": ["# Title\n", "Line 2"]
  },
  {
   "cell_type": "code",
   "execution_count": 3,
   "id": "c1",
   "metadata": {"tags": ["parameters"]},
   "outputs": [{"output_type": "stream", "name": "stdout", "text": ["ok\n"]}],
   "source": ["%time x = 1\n", "print(x)"]
  },
  {
   "cell_type": "raw",
   "id": "r1",
   "metadata": {},
   "source": [""]
  }
 ],
 "metadata": {
  "kernelspec": {"display_name": "Python 3", "language": "python", "name": "python3"}
 },
 "nbformat": 4,
 "nbformat_minor": 5
}"##;

    let opts = ConvertOptions::default();
    let nb_summary = inspect_ipynb(nb_json, &opts).expect("inspect_ipynb").value;
    assert_eq!(nb_summary.total_cells, 3);
    assert_eq!(nb_summary.code_cells, 1);
    assert_eq!(nb_summary.markdown_cells, 1);
    assert_eq!(nb_summary.raw_cells, 1);
    assert_eq!(nb_summary.cells_with_outputs, 1);
    assert_eq!(nb_summary.cells_with_attachments, 1);
    assert!(nb_summary.has_magics);
    assert_eq!(nb_summary.kernelspec_name.as_deref(), Some("python3"));
    assert_eq!(nb_summary.language.as_deref(), Some("python"));
    assert_eq!(nb_summary.cells[0].tags, vec!["intro", "pinned"]);
    assert_eq!(nb_summary.cells[0].line_count, 2);
    assert_eq!(nb_summary.cells[2].line_count, 0);

    let py = ipynb_to_py(nb_json, &opts).unwrap().value;
    let py_summary = inspect_py(&py, &opts).expect("inspect_py").value;
    assert_eq!(py_summary.total_cells, 3);
    assert!(py_summary.has_magics);
    assert_eq!(py_summary.kernelspec_name.as_deref(), Some("python3"));

    let rt = verify_roundtrip(nb_json, &opts).expect("verify_roundtrip").value;
    assert!(rt.ok);
    assert_eq!(rt.checked_cells, 3);
    assert!(rt.drifted_cells.is_empty());
    assert!(!version().is_empty());
}

#[test]
fn clear_outputs_on_change_option_works_in_merge() {
    let nb = NotebookIR {
        nbformat: 4,
        nbformat_minor: 5,
        metadata: Map::new(),
        cells: vec![
            CellIR {
                id: "unchanged".into(),
                cell_type: CellType::Code,
                source: "a = 1".into(),
                metadata: Map::new(),
                execution_count: Some(1),
                outputs: Some(vec![json!({"output_type": "stream", "name": "stdout", "text": ["1\n"]})]),
                attachments: None,
            },
            CellIR {
                id: "edited".into(),
                cell_type: CellType::Code,
                source: "b = 2".into(),
                metadata: Map::new(),
                execution_count: Some(2),
                outputs: Some(vec![json!({"output_type": "stream", "name": "stdout", "text": ["2\n"]})]),
                attachments: None,
            },
        ],
    };

    let orig_json = emit_ipynb(&nb, &ConvertOptions::default()).unwrap().value;
    let py = ipynb_to_py(&orig_json, &ConvertOptions::default()).unwrap().value;
    let edited_py = py.replace("b = 2", "b = 999");

    let opts = ConvertOptions {
        clear_outputs_on_change: true,
        ..ConvertOptions::default()
    };
    let merged = merge_py_into_ipynb(&edited_py, &orig_json, &opts)
        .expect("merge with clear_outputs_on_change")
        .value;
    let merged_ir = parse_ipynb(&merged, &ConvertOptions::default()).unwrap().value;

    // Unchanged cell keeps its output & execution count!
    assert_eq!(merged_ir.cells[0].execution_count, Some(1));
    assert_eq!(merged_ir.cells[0].outputs.as_ref().unwrap().len(), 1);

    // Edited cell has its stale output & execution count cleared!
    assert_eq!(merged_ir.cells[1].source, "b = 999");
    assert_eq!(merged_ir.cells[1].execution_count, None);
    assert!(merged_ir.cells[1].outputs.as_ref().unwrap().is_empty());
}

#[test]
fn sanitizes_corrupt_outputs_instead_of_failing_whole_notebook() {
    let corrupt_nb = r#"{
 "cells": [
  {
   "cell_type": "code",
   "execution_count": 1,
   "id": "c1",
   "metadata": {},
   "outputs": [
    {"output_type": "stream", "name": "stdout", "text": ["good output\n"]},
    {"output_type": "totally_custom_broken_widget", "weird_field": 12345}
   ],
   "source": ["print('important code')"]
  }
 ],
 "metadata": {},
 "nbformat": 4,
 "nbformat_minor": 5
}"#;

    let res = parse_ipynb(corrupt_nb, &ConvertOptions::default())
        .expect("should recover notebook by dropping corrupt output");
    assert_eq!(res.value.cells.len(), 1);
    assert_eq!(res.value.cells[0].source, "print('important code')");
    // Good output survived, corrupt output safely dropped without failing the notebook!
    assert_eq!(res.value.cells[0].outputs.as_ref().unwrap().len(), 1);
}

#[test]
fn warns_on_non_python_kernel_during_py_emit() {
    let r_nb = r#"{
 "cells": [
  {
   "cell_type": "code",
   "execution_count": null,
   "id": "r1",
   "metadata": {},
   "outputs": [],
   "source": ["x <- c(1, 2, 3)"]
  }
 ],
 "metadata": {
  "kernelspec": {"display_name": "R", "language": "R", "name": "ir"}
 },
 "nbformat": 4,
 "nbformat_minor": 5
}"#;

    let res = ipynb_to_py(r_nb, &ConvertOptions::default()).expect("emit should succeed");
    assert!(res
        .diagnostics
        .iter()
        .any(|d| d.code == "NON_PYTHON_KERNEL"));
}

#[test]
fn ipython_magic_policy_is_bidirectional() {
    let opts = ConvertOptions {
        magic_policy: arctic_core::MagicPolicy::Ipython,
        ..ConvertOptions::default()
    };
    let nb = r#"{
 "cells": [
  {
   "cell_type": "code",
   "execution_count": null,
   "id": "m1",
   "metadata": {},
   "outputs": [],
   "source": ["%matplotlib inline\n", "!pip install numpy\n", "x = 1"]
  },
  {
   "cell_type": "code",
   "execution_count": null,
   "id": "m2",
   "metadata": {},
   "outputs": [],
   "source": ["%%bash\n", "echo hello"]
  }
 ],
 "metadata": {},
 "nbformat": 4,
 "nbformat_minor": 5
}"#;

    let py = ipynb_to_py(nb, &opts).unwrap().value;
    assert!(py.contains("get_ipython().run_line_magic"));
    assert!(py.contains("get_ipython().system"));
    assert!(py.contains("get_ipython().run_cell_magic"));

    let back = arctic_core::py_to_ipynb(&py, &opts).unwrap().value;
    let rt = parse_ipynb(&back, &opts).unwrap().value;
    assert_eq!(rt.cells[0].source, "%matplotlib inline\n!pip install numpy\nx = 1");
    assert_eq!(rt.cells[1].source, "%%bash\necho hello");
}
