use arctic_core::{
    ipynb_to_py, merge_py_into_ipynb, parse_ipynb, py_to_ipynb, CellType, ConvertOptions,
    MagicPolicy, MetadataPolicy,
};

fn rich_sample_ipynb() -> &'static str {
    r##"{
 "cells": [
  {
   "attachments": {
    "dot.png": {
     "image/png": "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="
    }
   },
   "cell_type": "markdown",
   "id": "md-intro",
   "metadata": {
    "tags": ["intro"]
   },
   "source": [
    "# Arctic Notebook\n",
    "\n",
    "This has a heading, a blank line, and an embedded image:\n",
    "![dot](attachment:dot.png)"
   ]
  },
  {
   "cell_type": "code",
   "execution_count": 1,
   "id": "code-magic",
   "metadata": {
    "tags": ["parameters"]
   },
   "outputs": [
    {
     "name": "stdout",
     "output_type": "stream",
     "text": ["42\n"]
    }
   ],
   "source": [
    "%matplotlib inline\n",
    "!echo hello\n",
    "query = \"\"\"\n",
    "# %%\n",
    "SELECT * FROM arctic;\n",
    "\"\"\"\n",
    "print(42)"
   ]
  },
  {
   "cell_type": "code",
   "execution_count": 2,
   "id": "code-bash",
   "metadata": {},
   "outputs": [],
   "source": [
    "%%bash\n",
    "echo \"running bash\"\n",
    "ls -la"
   ]
  },
  {
   "cell_type": "raw",
   "id": "raw-01",
   "metadata": {},
   "source": [
    "Raw LaTeX: \\alpha + \\beta"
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
}"##
}

#[test]
fn full_ipynb_py_ipynb_roundtrip_preserves_structure_and_edge_cases() {
    let opts = ConvertOptions::default();
    let original_ir = parse_ipynb(rich_sample_ipynb(), &opts)
        .expect("parse original")
        .value;

    let py_res = ipynb_to_py(rich_sample_ipynb(), &opts).expect("ipynb -> py");
    assert!(
        py_res.value.contains("# %matplotlib inline"),
        "line magic should be commented"
    );
    assert!(
        py_res.value.contains("# %%bash"),
        "cell magic should be commented"
    );

    let nb_res = py_to_ipynb(&py_res.value, &opts).expect("py -> ipynb");
    let roundtripped_ir = parse_ipynb(&nb_res.value, &opts)
        .expect("parse roundtripped")
        .value;

    assert_eq!(original_ir.metadata, roundtripped_ir.metadata);
    assert_eq!(original_ir.cells.len(), roundtripped_ir.cells.len());

    for (orig, rt) in original_ir.cells.iter().zip(roundtripped_ir.cells.iter()) {
        assert_eq!(orig.id, rt.id);
        assert_eq!(orig.cell_type, rt.cell_type);
        assert_eq!(orig.source, rt.source);
        assert_eq!(orig.metadata, rt.metadata);
    }
}

#[test]
fn py_to_ipynb_to_py_is_idempotent() {
    let opts = ConvertOptions::default();
    let pass1_py = ipynb_to_py(rich_sample_ipynb(), &opts)
        .expect("pass1 ipynb -> py")
        .value;
    let pass1_nb = py_to_ipynb(&pass1_py, &opts)
        .expect("pass1 py -> ipynb")
        .value;
    let pass2_py = ipynb_to_py(&pass1_nb, &opts)
        .expect("pass2 ipynb -> py")
        .value;

    assert_eq!(pass1_py, pass2_py, "py -> ipynb -> py must be strictly idempotent");
}

#[test]
fn merge_preserves_outputs_execution_counts_and_attachments() {
    let opts = ConvertOptions::default();
    let py = ipynb_to_py(rich_sample_ipynb(), &opts)
        .expect("ipynb -> py")
        .value;

    // Simulate user editing the code cell in Electron.
    let edited_py = py.replace("print(42)", "print(99)");

    let merged = merge_py_into_ipynb(&edited_py, rich_sample_ipynb(), &opts)
        .expect("merge should succeed");
    assert!(merged
        .diagnostics
        .iter()
        .any(|d| d.code == "MERGED_EXISTING_STATE"));

    let merged_ir = parse_ipynb(&merged.value, &opts)
        .expect("parse merged")
        .value;

    // Markdown attachment survived!
    assert!(merged_ir.cells[0].attachments.is_some());
    // Code cell source updated, while execution count & outputs survived!
    assert!(merged_ir.cells[1].source.contains("print(99)"));
    assert_eq!(merged_ir.cells[1].execution_count, Some(1));
    assert_eq!(
        merged_ir.cells[1].outputs.as_ref().map(|o| o.len()),
        Some(1)
    );
}

#[test]
fn plain_python_script_without_markers_becomes_single_code_cell() {
    let script = "\u{feff}import math\r\n\r\nprint(math.pi)\r\n";
    let opts = ConvertOptions::default();
    let nb_json = py_to_ipynb(script, &opts).expect("plain py -> ipynb").value;
    let ir = parse_ipynb(&nb_json, &opts).expect("parse").value;

    assert_eq!(ir.cells.len(), 1);
    assert_eq!(ir.cells[0].cell_type, CellType::Code);
    assert_eq!(ir.cells[0].source, "import math\n\nprint(math.pi)");
}

#[test]
fn clean_export_mode_strips_magics_and_metadata() {
    let opts = ConvertOptions {
        magic_policy: MagicPolicy::Strip,
        metadata_policy: MetadataPolicy::None,
        ..ConvertOptions::default()
    };
    let res = ipynb_to_py(rich_sample_ipynb(), &opts).expect("clean export");
    assert!(!res.value.contains("# ---"));
    assert!(!res.value.contains("%matplotlib"));
    assert!(!res.value.contains("%%bash"));
    assert!(res.diagnostics.iter().any(|d| d.code == "STRIPPED_MAGIC"));
    assert!(res
        .diagnostics
        .iter()
        .any(|d| d.code == "STRIPPED_CELL_MAGIC"));
}
