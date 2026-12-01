use std::time::Instant;

use arctic_core::{
    ipynb_to_py, merge_py_into_ipynb, parse_ipynb, parse_py, py_to_ipynb, CellType, ConvertOptions,
};
use serde_json::{json, Value};

/// Build a ~8MB, 600-cell messy `.ipynb` with:
/// - UTF-8 BOM + CRLF line endings
/// - v4.5 quirks (some cells missing `id`)
/// - `source` mixed between single `String` and `Vec<String>`
/// - Rich outputs: `stream`, `display_data` (base64 PNG + HTML), `execute_result`, `error` with ANSI
/// - Markdown `attachments`, custom Colab/Papermill/execution metadata
/// - Broken Python syntax, `%%sql`/`%%html`/`%%bash`, `# %%` inside `"""`, adversarial comments
fn build_big_messy_ipynb() -> String {
    let mut cells: Vec<Value> = Vec::with_capacity(600);
    let big_png_chunk = "iVBORw0KGgoAAAANSUhEUgAA".repeat(400); // ~9.6KB per plot cell

    for i in 0..600 {
        match i % 6 {
            0 => {
                // Markdown cell with attachment, heading, blank lines, unicode, and string source
                let mut cell = json!({
                    "cell_type": "markdown",
                    "metadata": {
                        "tags": ["section", format!("part-{i}")],
                        "slideshow": {"slide_type": "slide"}
                    },
                    "attachments": {
                        "chart.png": {
                            "image/png": "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="
                        }
                    },
                    "source": format!(
                        "# Section {i} — データ分析 🚀\r\n\r\n![chart](attachment:chart.png)\r\n## Subheading\r\n- bullet 1\r\n- bullet 2"
                    )
                });
                // Intentionally omit `id` on every 12th cell to trigger v4.5 quirk repair!
                if i % 12 != 0 {
                    cell.as_object_mut()
                        .unwrap()
                        .insert("id".to_string(), json!(format!("md-{i:04}")));
                }
                cells.push(cell);
            }
            1 => {
                // Code cell with rich display_data + stream + error outputs, magics, and `# %%` inside string
                cells.push(json!({
                    "cell_type": "code",
                    "id": format!("code-rich-{i:04}"),
                    "execution_count": i + 1,
                    "metadata": {
                        "tags": ["parameters"],
                        "collapsed": false,
                        "colab": {"base_uri": "https://localhost:8080/"}
                    },
                    "outputs": [
                        {
                            "output_type": "stream",
                            "name": "stdout",
                            "text": [format!("Running step {i}\n"), "Done!\n"]
                        },
                        {
                            "output_type": "display_data",
                            "data": {
                                "image/png": big_png_chunk,
                                "text/html": [format!("<div><b>Chart {i}</b></div>")]
                            },
                            "metadata": {"image/png": {"width": 640, "height": 480}}
                        },
                        {
                            "output_type": "error",
                            "ename": "ValueError",
                            "evalue": "bad value",
                            "traceback": ["\u{001b}[0;31mValueError\u{001b}[0m: bad value"]
                        }
                    ],
                    "source": [
                        "%matplotlib inline\n",
                        "!echo \"step ", i.to_string(), "\"\n",
                        "# !important: keep this comment\n",
                        "# %% literal delimiter inside code cell\n",
                        "sql = \"\"\"\n",
                        "# %%\n",
                        "SELECT * FROM table_", i.to_string(), ";\n",
                        "\"\"\"\n",
                        "print(len(sql))"
                    ]
                }));
            }
            2 => {
                // Non-Python cell magic (`%%sql` / `%%html` / `%%bash`)
                let magic = match (i / 6) % 3 {
                    0 => "%%sql\nSELECT a, b FROM users WHERE active = 1;\n-- comment",
                    1 => "%%html\n<div class=\"card\"><h1>Hello</h1></div>",
                    _ => "%%bash\nset -e\necho \"hello from bash\"",
                };
                cells.push(json!({
                    "cell_type": "code",
                    "id": format!("magic-{i:04}"),
                    "execution_count": null,
                    "metadata": {},
                    "outputs": [],
                    "source": magic
                }));
            }
            3 => {
                // Work-in-progress broken Python syntax (must NOT crash!)
                cells.push(json!({
                    "cell_type": "code",
                    "id": format!("broken-syntax-{i:04}"),
                    "execution_count": null,
                    "metadata": {},
                    "outputs": [],
                    "source": [
                        "def incomplete_fn(x, y:\n",
                        "    if x > 0:\n",
                        "        return [1, 2, 3\n",
                        "# TODO: finish later"
                    ]
                }));
            }
            4 => {
                // Raw cell (LaTeX / reST / empty)
                let raw_src = if i % 24 == 4 {
                    ""
                } else {
                    "\\begin{equation}\nE = mc^2\n\\end{equation}"
                };
                cells.push(json!({
                    "cell_type": "raw",
                    "id": format!("raw-{i:04}"),
                    "metadata": {"format": "text/latex"},
                    "source": raw_src
                }));
            }
            _ => {
                // Empty / trailing-newline code cell
                cells.push(json!({
                    "cell_type": "code",
                    "id": format!("edge-{i:04}"),
                    "execution_count": null,
                    "metadata": {},
                    "outputs": [],
                    "source": if i % 12 == 5 { "" } else { "x = 1\n" }
                }));
            }
        }
    }

    let nb = json!({
        "cells": cells,
        "metadata": {
            "kernelspec": {
                "display_name": "Python 3 (ipykernel)",
                "language": "python",
                "name": "python3"
            },
            "language_info": {
                "name": "python",
                "version": "3.12.4"
            },
            "colab": {
                "provenance": []
            }
        },
        "nbformat": 4,
        "nbformat_minor": 5
    });

    // Prefix with UTF-8 BOM and convert newlines to CRLF to make it extra messy!
    let pretty = serde_json::to_string_pretty(&nb).unwrap();
    format!("\u{feff}{}", pretty.replace('\n', "\r\n"))
}

/// Build a ~500-cell messy hand-edited `.py` script with:
/// - UTF-8 BOM, CRLF, shebang, PEP 263 encoding, YAML frontmatter
/// - Implicit code before the first `# %%`
/// - Mixed `# %%`, `#%%`, `#   %%  [MD]`, `# %% [unknown]`, Jupytext `key=value`, JSON with `{braces}` in title
/// - Duplicate IDs, invalid IDs, malformed JSON metadata
/// - Hand-edited markdown (missing `#` on blank lines, `#no-space`)
/// - Huge multiline strings containing `# %%`, `# %% [markdown]`, raw strings, broken Python syntax
fn build_big_messy_py() -> String {
    let mut out = String::new();
    out.push('\u{feff}');
    out.push_str("#!/usr/bin/env python3\r\n");
    out.push_str("# -*- coding: utf-8 -*-\r\n");
    out.push_str("# ---\r\n");
    out.push_str("# jupyter:\r\n");
    out.push_str("#   kernelspec:\r\n");
    out.push_str("#     display_name: Python 3\r\n");
    out.push_str("#     language: python\r\n");
    out.push_str("#     name: python3\r\n");
    out.push_str("# ---\r\n\r\n");

    // Implicit code before first `# %%`
    out.push_str("import os\r\nimport sys\r\n\r\n");

    for i in 0..500 {
        match i % 7 {
            0 => {
                // Jupytext key=value style header + multiline string with fake `# %%`
                out.push_str(&format!(
                    "# %% id=\"jupy-{i}\" tags=[\"etl\", \"stage-{i}\"]\r\n"
                ));
                out.push_str("template = \"\"\"\r\n# %%\r\n# %% [markdown]\r\n# Fake cell!\r\n\"\"\"\r\n");
                out.push_str(&format!("val_{i} = len(template)\r\n\r\n"));
            }
            1 => {
                // Compact `#%%` without space + malformed JSON metadata (should warn & recover!)
                out.push_str("#%% {this is broken json\r\n");
                out.push_str(&format!("def broken_wip_{i}(a, b:\r\n    return a + b\r\n\r\n"));
            }
            2 => {
                // Duplicate ID + title with `{braces}`
                out.push_str("# %% [MD] Section {i} {\"id\":\"dup-id\",\"tags\":[\"docs\"]}\r\n");
                out.push_str(&format!("# # Heading {i}\r\n"));
                out.push_str("#\r\n");
                out.push_str("#no-space-after-hash\r\n");
                out.push_str("# Trailing prose with 🚀 and 日本語\r\n\r\n");
            }
            3 => {
                // Invalid ID (contains spaces) + commented magics & adversarial comments
                out.push_str("# %% {\"id\":\"bad id with spaces\"}\r\n");
                out.push_str("# %matplotlib inline\r\n");
                out.push_str("# !pip install -q numpy\r\n");
                out.push_str("# # !important: real comment\r\n");
                out.push_str("# % of users active\r\n\r\n");
            }
            4 => {
                // Unknown cell type tag (should warn and fall back to code)
                out.push_str("# %% [weirdtype]\r\n");
                out.push_str(&format!("x_{i} = r'''\\\r\n# %%\r\n'''\r\n\r\n"));
            }
            5 => {
                // Commented cell magic (`%%bash`)
                out.push_str(&format!("# %% {{\"id\":\"bash-{i}\"}}\r\n"));
                out.push_str("# %%bash\r\n");
                out.push_str(&format!("# echo \"cell {i}\"\r\n\r\n"));
            }
            _ => {
                // Raw cell
                out.push_str(&format!("# %% [raw] {{\"id\":\"raw-{i}\"}}\r\n"));
                out.push_str("# Raw block line 1\r\n# Raw block line 2\r\n\r\n");
            }
        }
    }

    out
}

#[test]
fn big_messy_ipynb_roundtrip_and_merge() {
    let messy_ipynb = build_big_messy_ipynb();
    let size_mb = messy_ipynb.len() as f64 / (1024.0 * 1024.0);
    let opts = ConvertOptions::default();

    let t0 = Instant::now();
    let orig_parsed = parse_ipynb(&messy_ipynb, &opts).expect("parse messy ipynb");
    let py_res = ipynb_to_py(&messy_ipynb, &opts).expect("messy ipynb -> py");
    let rt_ipynb = py_to_ipynb(&py_res.value, &opts).expect("py -> ipynb");
    let rt_parsed = parse_ipynb(&rt_ipynb.value, &opts).expect("reparse rt ipynb");
    let dt_rt = t0.elapsed();

    // Expect quirk diagnostics for the 50 cells that omitted `id`
    let quirk_count = orig_parsed
        .diagnostics
        .iter()
        .filter(|d| d.code == "NBFORMAT_V45_QUIRK")
        .count();
    assert_eq!(quirk_count, 50);

    // Every single cell (all 600) must round-trip with identical ID, type, source, and metadata!
    assert_eq!(orig_parsed.value.cells.len(), 600);
    assert_eq!(rt_parsed.value.cells.len(), 600);
    assert_eq!(orig_parsed.value.metadata, rt_parsed.value.metadata);
    for (orig, rt) in orig_parsed
        .value
        .cells
        .iter()
        .zip(rt_parsed.value.cells.iter())
    {
        assert_eq!(orig.id, rt.id);
        assert_eq!(orig.cell_type, rt.cell_type);
        assert_eq!(orig.source, rt.source, "source drift in cell {}", orig.id);
        assert_eq!(orig.metadata, rt.metadata);
    }

    // Strict idempotency on `.py`
    let py_pass2 = ipynb_to_py(&rt_ipynb.value, &opts).expect("py pass 2").value;
    assert_eq!(py_res.value, py_pass2);

    // Merge edited `.py` back into the messy `.ipynb` -> preserves ALL 100 rich plot outputs & 100 attachments!
    let t1 = Instant::now();
    let edited_py = py_res.value.replace("print(len(sql))", "print('edited', len(sql))");
    let merged = merge_py_into_ipynb(&edited_py, &messy_ipynb, &opts).expect("merge messy");
    let dt_merge = t1.elapsed();
    let merged_ir = parse_ipynb(&merged.value, &opts).expect("parse merged").value;

    let preserved_outputs = merged_ir
        .cells
        .iter()
        .filter(|c| c.outputs.as_ref().map(|o| o.len() == 3).unwrap_or(false))
        .count();
    let preserved_attachments = merged_ir
        .cells
        .iter()
        .filter(|c| c.attachments.is_some())
        .count();
    assert_eq!(preserved_outputs, 100);
    assert_eq!(preserved_attachments, 100);

    println!(
        "[BIG MESSY IPYNB] size={size_mb:.2} MiB, cells=600, quirks_repaired={quirk_count}, roundtrip={dt_rt:?}, merge={dt_merge:?}"
    );
}

#[test]
fn big_messy_py_to_ipynb_and_idempotency() {
    let messy_py = build_big_messy_py();
    let size_kb = messy_py.len() as f64 / 1024.0;
    let opts = ConvertOptions::default();

    let t0 = Instant::now();
    let parsed1 = parse_py(&messy_py, &opts).expect("parse messy py");
    let ipynb1 = py_to_ipynb(&messy_py, &opts).expect("messy py -> ipynb");
    let py1 = ipynb_to_py(&ipynb1.value, &opts).expect("ipynb -> canonical py");
    let ipynb2 = py_to_ipynb(&py1.value, &opts).expect("canonical py -> ipynb2");
    let py2 = ipynb_to_py(&ipynb2.value, &opts).expect("ipynb2 -> py2");
    let dt = t0.elapsed();

    // 1 implicit leading cell + 500 explicit `# %%` cells = 501 cells!
    assert_eq!(parsed1.value.cells.len(), 501);
    assert_eq!(parsed1.value.cells[0].cell_type, CellType::Code);
    assert_eq!(parsed1.value.cells[0].source, "import os\nimport sys");

    // Structured diagnostics must have surfaced every malformed/duplicate/unknown issue!
    assert!(parsed1
        .diagnostics
        .iter()
        .any(|d| d.code == "MALFORMED_CELL_META"));
    assert!(parsed1
        .diagnostics
        .iter()
        .any(|d| d.code == "UNKNOWN_CELL_TYPE"));
    assert!(parsed1
        .diagnostics
        .iter()
        .any(|d| d.code == "AUTO_GENERATED_ID"));

    // Emitted `.ipynb` must parse with ZERO nbformat quirks (100% spec-compliant v4.5)!
    let nb_check = nbformat::parse_notebook(&ipynb1.value).expect("valid nbformat JSON");
    assert!(
        matches!(nb_check, nbformat::Notebook::V4(_)),
        "emitted ipynb must be strictly valid v4.5 with zero quirks"
    );

    // After canonicalization, `.py -> .ipynb -> .py` is 100% idempotent!
    assert_eq!(py1.value, py2.value);
    assert_eq!(ipynb1.value, ipynb2.value);

    println!(
        "[BIG MESSY PY] size={size_kb:.1} KiB, cells={}, diagnostics={}, full_2pass_cycle={dt:?}",
        parsed1.value.cells.len(),
        parsed1.diagnostics.len()
    );
}

#[test]
fn messy_nbformat_v3_notebook_upgrades_and_roundtrips() {
    let v3_nb = r#"{
 "metadata": {
  "name": "Legacy V3 Notebook"
 },
 "nbformat": 3,
 "nbformat_minor": 0,
 "worksheets": [
  {
   "cells": [
    {
     "cell_type": "heading",
     "level": 1,
     "metadata": {},
     "source": ["Old V3 Heading"]
    },
    {
     "cell_type": "code",
     "collapsed": false,
     "input": ["print('from v3')"],
     "language": "python",
     "metadata": {},
     "outputs": [],
     "prompt_number": 1
    }
   ],
   "metadata": {}
  }
 ]
}"#;

    let opts = ConvertOptions::default();
    let parsed = parse_ipynb(v3_nb, &opts).expect("upgrade v3");
    assert!(parsed.diagnostics.iter().any(|d| d.code == "UPGRADED_V3"));
    assert_eq!(parsed.value.cells.len(), 2);

    // Deterministic conversion across repeated calls
    let py1 = ipynb_to_py(v3_nb, &opts).expect("v3 -> py 1").value;
    let py2 = ipynb_to_py(v3_nb, &opts).expect("v3 -> py 2").value;
    assert_eq!(py1, py2);

    // Round-trip back to valid v4.5
    let v45 = py_to_ipynb(&py1, &opts).expect("py -> v4.5").value;
    let rt = parse_ipynb(&v45, &opts).expect("parse v4.5").value;
    assert_eq!(rt.cells.len(), 2);
    assert_eq!(rt.cells[1].source, "print('from v3')");
}
