use std::time::Instant;

use arctic_core::{
    emit_ipynb, ipynb_to_py, merge_py_into_ipynb, parse_ipynb, parse_py, py_to_ipynb, CellIR,
    CellType, ConvertOptions, LineEndingPolicy, MetadataPolicy, NotebookIR,
};
use serde_json::{json, Map};

#[test]
fn stress_1000_cell_notebook_roundtrip_and_speed() {
    let mut cells = Vec::with_capacity(1000);
    for i in 0..1000 {
        let cell = match i % 3 {
            0 => CellIR {
                id: format!("code-{i:04}"),
                cell_type: CellType::Code,
                source: format!(
                    "# Cell {i}\n%time x_{i} = {i} * 2\ns = \"\"\"\n# %%\ninside string {i}\n\"\"\"\nprint(x_{i})"
                ),
                metadata: Map::new(),
                execution_count: Some(i as u64 + 1),
                outputs: Some(vec![json!({
                    "output_type": "stream",
                    "name": "stdout",
                    "text": [format!("{}\n", i * 2)]
                })]),
                attachments: None,
            },
            1 => CellIR {
                id: format!("md-{i:04}"),
                cell_type: CellType::Markdown,
                source: format!("# Section {i}\n\nParagraph with `code` and **bold**.\n## Sub {i}"),
                metadata: Map::new(),
                execution_count: None,
                outputs: None,
                attachments: None,
            },
            _ => CellIR {
                id: format!("raw-{i:04}"),
                cell_type: CellType::Raw,
                source: format!("Raw block {i}\nLine 2"),
                metadata: Map::new(),
                execution_count: None,
                outputs: None,
                attachments: None,
            },
        };
        cells.push(cell);
    }

    let nb = NotebookIR {
        nbformat: 4,
        nbformat_minor: 5,
        metadata: Map::new(),
        cells,
    };

    let opts = ConvertOptions::default();
    let ipynb_json = emit_ipynb(&nb, &opts).expect("emit 1000-cell ipynb").value;

    let start = Instant::now();
    let py = ipynb_to_py(&ipynb_json, &opts).expect("1000-cell ipynb->py").value;
    let back = py_to_ipynb(&py, &opts).expect("1000-cell py->ipynb").value;
    let elapsed = start.elapsed();

    let rt = parse_ipynb(&back, &opts).expect("parse rt").value;
    assert_eq!(rt.cells.len(), 1000);
    for (orig, after) in nb.cells.iter().zip(rt.cells.iter()) {
        assert_eq!(orig.id, after.id);
        assert_eq!(orig.cell_type, after.cell_type);
        assert_eq!(orig.source, after.source);
    }

    // Should finish well under 2 seconds even in unoptimized debug builds.
    assert!(
        elapsed.as_secs_f64() < 2.0,
        "1000-cell round-trip took too long: {elapsed:?}"
    );
}

#[test]
fn stress_5mb_base64_output_merge_preserves_payload() {
    let big_b64 = "A".repeat(5 * 1024 * 1024); // 5 MiB base64 payload
    let nb = NotebookIR {
        nbformat: 4,
        nbformat_minor: 5,
        metadata: Map::new(),
        cells: vec![CellIR {
            id: "plot-cell".to_string(),
            cell_type: CellType::Code,
            source: "plot(x, y)".to_string(),
            metadata: Map::new(),
            execution_count: Some(7),
            outputs: Some(vec![json!({
                "output_type": "display_data",
                "data": {
                    "image/png": big_b64
                },
                "metadata": {}
            })]),
            attachments: None,
        }],
    };

    let opts = ConvertOptions::default();
    let orig_json = emit_ipynb(&nb, &opts).expect("emit big ipynb").value;
    let py = ipynb_to_py(&orig_json, &opts).expect("to py").value;
    let edited_py = py.replace("plot(x, y)", "plot(x, y, color='blue')");

    let merged_json = merge_py_into_ipynb(&edited_py, &orig_json, &opts)
        .expect("merge 5MB notebook")
        .value;
    let merged_ir = parse_ipynb(&merged_json, &opts).expect("parse merged").value;

    assert_eq!(merged_ir.cells[0].source, "plot(x, y, color='blue')");
    assert_eq!(merged_ir.cells[0].execution_count, Some(7));
    let out_str = merged_ir.cells[0].outputs.as_ref().unwrap()[0].to_string();
    assert!(out_str.len() > 5 * 1024 * 1024);
}

#[test]
fn empty_notebook_empty_cells_and_trailing_newlines() {
    let opts = ConvertOptions::default();

    // 1. Completely empty notebook
    let empty_nb = NotebookIR::default();
    let empty_json = emit_ipynb(&empty_nb, &opts).unwrap().value;
    let empty_py = ipynb_to_py(&empty_json, &opts).unwrap().value;
    let empty_back = py_to_ipynb(&empty_py, &opts).unwrap().value;
    assert_eq!(parse_ipynb(&empty_back, &opts).unwrap().value.cells.len(), 0);

    // 2. Empty code, empty markdown, empty raw, and cells with trailing newlines
    let tricky_nb = NotebookIR {
        nbformat: 4,
        nbformat_minor: 5,
        metadata: Map::new(),
        cells: vec![
            CellIR {
                id: "empty-code".into(),
                cell_type: CellType::Code,
                source: "".into(),
                metadata: Map::new(),
                execution_count: None,
                outputs: Some(vec![]),
                attachments: None,
            },
            CellIR {
                id: "empty-md".into(),
                cell_type: CellType::Markdown,
                source: "".into(),
                metadata: Map::new(),
                execution_count: None,
                outputs: None,
                attachments: None,
            },
            CellIR {
                id: "trailing-nl".into(),
                cell_type: CellType::Code,
                source: "a = 1\n".into(),
                metadata: Map::new(),
                execution_count: None,
                outputs: Some(vec![]),
                attachments: None,
            },
            CellIR {
                id: "md-only-nl".into(),
                cell_type: CellType::Markdown,
                source: "\n".into(),
                metadata: Map::new(),
                execution_count: None,
                outputs: None,
                attachments: None,
            },
            CellIR {
                id: "last-empty".into(),
                cell_type: CellType::Code,
                source: "".into(),
                metadata: Map::new(),
                execution_count: None,
                outputs: Some(vec![]),
                attachments: None,
            },
        ],
    };

    let json = emit_ipynb(&tricky_nb, &opts).unwrap().value;
    let py = ipynb_to_py(&json, &opts).unwrap().value;
    let back = py_to_ipynb(&py, &opts).unwrap().value;
    let rt = parse_ipynb(&back, &opts).unwrap().value;

    assert_eq!(rt.cells.len(), tricky_nb.cells.len());
    for (orig, after) in tricky_nb.cells.iter().zip(rt.cells.iter()) {
        assert_eq!(orig.id, after.id, "id mismatch for {}", orig.id);
        assert_eq!(orig.cell_type, after.cell_type);
        assert_eq!(orig.source, after.source, "source mismatch for {}", orig.id);
    }
}

#[test]
fn adversarial_comments_that_look_like_magics_do_not_corrupt() {
    let opts = ConvertOptions::default();
    let nb = NotebookIR {
        nbformat: 4,
        nbformat_minor: 5,
        metadata: Map::new(),
        cells: vec![
            CellIR {
                id: "c-comments".into(),
                cell_type: CellType::Code,
                source: concat!(
                    "# !important: do not execute\n",
                    "# %matplotlib inline\n",
                    "# # %timeit nested\n",
                    "# % of users who clicked\n",
                    "# ?why is this here\n",
                    "%matplotlib inline\n",
                    "!echo actual_shell"
                )
                .into(),
                metadata: Map::new(),
                execution_count: None,
                outputs: Some(vec![]),
                attachments: None,
            },
            CellIR {
                id: "c-commented-cell-magic".into(),
                cell_type: CellType::Code,
                source: "# %%bash\n# echo this was commented out in jupyter".into(),
                metadata: Map::new(),
                execution_count: None,
                outputs: Some(vec![]),
                attachments: None,
            },
        ],
    };

    let json = emit_ipynb(&nb, &opts).unwrap().value;
    let py = ipynb_to_py(&json, &opts).unwrap().value;
    let back = py_to_ipynb(&py, &opts).unwrap().value;
    let rt = parse_ipynb(&back, &opts).unwrap().value;

    assert_eq!(rt.cells[0].source, nb.cells[0].source);
    assert_eq!(rt.cells[1].source, nb.cells[1].source);
}

#[test]
fn unicode_emoji_cjk_and_title_braces_roundtrip() {
    let opts = ConvertOptions::default();
    let py_in = concat!(
        "# %% [markdown] Plot {x} vs {y} {\"id\":\"unicode-md\",\"tags\":[\"日本語\",\"🚀\"]}\n",
        "# # こんにちは世界 🌍\n",
        "# ∑ ∫ π ≠ ∞ — العربية\n",
        "\n",
        "# %% Compute {α} {\"id\":\"unicode-code\"}\n",
        "msg = \"\"\"\n",
        "# %% not a cell inside unicode string 🐍\n",
        "\"\"\"\n",
        "print(msg)\n"
    );

    let nb_json = py_to_ipynb(py_in, &opts).expect("parse unicode py").value;
    let ir = parse_ipynb(&nb_json, &opts).expect("parse ipynb").value;

    assert_eq!(ir.cells.len(), 2);
    assert_eq!(ir.cells[0].id, "unicode-md");
    assert_eq!(ir.cells[0].metadata.get("tags"), Some(&json!(["日本語", "🚀"])));
    assert!(ir.cells[0].source.contains("こんにちは世界 🌍"));
    assert_eq!(ir.cells[1].id, "unicode-code");
    assert!(ir.cells[1].source.contains("# %% not a cell inside unicode string 🐍"));
}

#[test]
fn unclosed_triple_quoted_string_emits_diagnostic_without_panicking() {
    let broken_py = "# %%\ns = \"\"\"unclosed string\n# %%\nx = 1\n";
    let res = parse_py(broken_py, &ConvertOptions::default()).expect("should not panic");
    assert!(res
        .diagnostics
        .iter()
        .any(|d| d.code == "UNCLOSED_STRING_LITERAL"));
}

#[test]
fn merge_falls_back_to_content_hash_when_ids_are_stripped() {
    let orig_nb = NotebookIR {
        nbformat: 4,
        nbformat_minor: 5,
        metadata: Map::new(),
        cells: vec![
            CellIR {
                id: "orig-a".into(),
                cell_type: CellType::Code,
                source: "a = 10".into(),
                metadata: Map::new(),
                execution_count: Some(3),
                outputs: Some(vec![json!({"output_type": "stream", "name": "stdout", "text": ["10\n"]})]),
                attachments: None,
            },
            CellIR {
                id: "orig-b".into(),
                cell_type: CellType::Code,
                source: "b = 20".into(),
                metadata: Map::new(),
                execution_count: Some(4),
                outputs: Some(vec![json!({"output_type": "stream", "name": "stdout", "text": ["20\n"]})]),
                attachments: None,
            },
        ],
    };

    let orig_json = emit_ipynb(&orig_nb, &ConvertOptions::default()).unwrap().value;

    // Export with MetadataPolicy::None (no cell IDs in `.py`) and reorder cells!
    let clean_py = "# %%\nb = 20\n\n# %%\na = 10\n";
    let merged = merge_py_into_ipynb(clean_py, &orig_json, &ConvertOptions::default())
        .expect("merge without IDs")
        .value;
    let merged_ir = parse_ipynb(&merged, &ConvertOptions::default()).unwrap().value;

    assert_eq!(merged_ir.cells[0].source, "b = 20");
    assert_eq!(merged_ir.cells[0].execution_count, Some(4));
    assert_eq!(merged_ir.cells[1].source, "a = 10");
    assert_eq!(merged_ir.cells[1].execution_count, Some(3));
}

#[test]
fn deterministic_output_on_legacy_v42_notebook() {
    let legacy = r##"{
 "cells": [
  {"cell_type": "markdown", "metadata": {}, "source": ["# Legacy"]},
  {"cell_type": "code", "execution_count": null, "metadata": {}, "outputs": [], "source": ["x = 1"]}
 ],
 "metadata": {},
 "nbformat": 4,
 "nbformat_minor": 2
}"##;
    let opts = ConvertOptions::default();
    let py1 = ipynb_to_py(legacy, &opts).unwrap().value;
    let py2 = ipynb_to_py(legacy, &opts).unwrap().value;
    assert_eq!(py1, py2, "legacy notebook conversion must be 100% deterministic");
}

#[test]
fn crlf_line_ending_policy_works() {
    let opts = ConvertOptions {
        line_endings: LineEndingPolicy::Crlf,
        metadata_policy: MetadataPolicy::None,
        ..ConvertOptions::default()
    };
    let nb = NotebookIR {
        nbformat: 4,
        nbformat_minor: 5,
        metadata: Map::new(),
        cells: vec![CellIR {
            id: "c1".into(),
            cell_type: CellType::Code,
            source: "x = 1\ny = 2".into(),
            metadata: Map::new(),
            execution_count: None,
            outputs: Some(vec![]),
            attachments: None,
        }],
    };
    let json = emit_ipynb(&nb, &ConvertOptions::default()).unwrap().value;
    let py = ipynb_to_py(&json, &opts).unwrap().value;
    assert!(py.contains("\r\n"));
    let back = py_to_ipynb(&py, &ConvertOptions::default()).unwrap().value;
    let rt = parse_ipynb(&back, &ConvertOptions::default()).unwrap().value;
    assert_eq!(rt.cells[0].source, "x = 1\ny = 2");
}
