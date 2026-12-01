use arctic_core::{
    emit_ipynb, ipynb_to_py, parse_ipynb, py_to_ipynb, CellIR, CellType, ConvertOptions, NotebookIR,
};
use proptest::prelude::*;
use serde_json::{json, Map};

/// Adversarial code snippets (all with balanced string quotes).
fn arb_code_chunk() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("x = 1".to_string()),
        Just("def f(a):\n    # %% indented comment\n    return a + 1".to_string()),
        Just("s = \"\"\"\n# %%\n# %% [markdown]\n%matplotlib inline\n!rm -rf\n\"\"\"".to_string()),
        Just("r = r'''\\\n# %%\n'''".to_string()),
        Just("%matplotlib inline".to_string()),
        Just("!echo hello world".to_string()),
        Just("df?".to_string()),
        Just("?len".to_string()),
        Just("# !important: do not run".to_string()),
        Just("# %matplotlib inline".to_string()),
        Just("# # %timeit nested".to_string()),
        Just("# % of users".to_string()),
        Just("# %% literal delimiter comment".to_string()),
        Just("# # %% double-escaped delimiter".to_string()),
        Just("# normal comment with 🐍 日本語".to_string()),
        Just("".to_string()),
    ]
}

fn arb_code_source() -> impl Strategy<Value = String> {
    prop_oneof![
        // Standard multi-chunk code cell
        prop::collection::vec(arb_code_chunk(), 0..6).prop_map(|v| v.join("\n")),
        // Cell magic block
        Just("%%bash\necho hi\n\nls -la".to_string()),
        // Commented-out cell magic block
        Just("# %%bash\n# echo commented out".to_string()),
    ]
}

fn arb_markdown_line() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("# Heading 1".to_string()),
        Just("## Heading 2".to_string()),
        Just("".to_string()),
        Just("Normal text with **bold** and `code`.".to_string()),
        Just("# %% looks like delimiter inside markdown".to_string()),
        Just("日本語と🚀と∑∫π".to_string()),
        Just("   indented line".to_string()),
        Just("---".to_string()),
    ]
}

fn arb_markdown_source() -> impl Strategy<Value = String> {
    prop::collection::vec(arb_markdown_line(), 0..6).prop_map(|v| v.join("\n"))
}

fn arb_cell_type() -> impl Strategy<Value = CellType> {
    prop_oneof![
        Just(CellType::Code),
        Just(CellType::Markdown),
        Just(CellType::Raw),
    ]
}

fn arb_tags() -> impl Strategy<Value = Option<Vec<String>>> {
    prop_oneof![
        Just(None),
        Just(Some(vec!["parameters".to_string()])),
        Just(Some(vec!["hide-input".to_string(), "🚀".to_string()])),
    ]
}

fn arb_cell() -> impl Strategy<Value = (CellType, String, Option<Vec<String>>)> {
    (arb_cell_type(), arb_tags()).prop_flat_map(|(ct, tags)| {
        let src_strat = match ct {
            CellType::Code => arb_code_source().boxed(),
            CellType::Markdown | CellType::Raw => arb_markdown_source().boxed(),
        };
        (Just(ct), src_strat, Just(tags))
    })
}

fn arb_notebook() -> impl Strategy<Value = NotebookIR> {
    (
        prop::collection::vec(arb_cell(), 0..10),
        any::<bool>(),
    )
        .prop_map(|(raw_cells, with_kernelspec)| {
            let mut metadata = Map::new();
            if with_kernelspec {
                metadata.insert(
                    "kernelspec".to_string(),
                    json!({
                        "display_name": "Python 3",
                        "language": "python",
                        "name": "python3"
                    }),
                );
            }

            let cells = raw_cells
                .into_iter()
                .enumerate()
                .map(|(i, (cell_type, source, tags))| {
                    let mut cell_meta = Map::new();
                    if let Some(t) = tags {
                        cell_meta.insert("tags".to_string(), json!(t));
                    }
                    CellIR {
                        id: format!("fuzz-cell-{i}"),
                        cell_type,
                        source,
                        metadata: cell_meta,
                        execution_count: None,
                        outputs: if cell_type == CellType::Code {
                            Some(Vec::new())
                        } else {
                            None
                        },
                        attachments: None,
                    }
                })
                .collect();

            NotebookIR {
                nbformat: 4,
                nbformat_minor: 5,
                metadata,
                cells,
            }
        })
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: std::env::var("ARCTIC_FUZZ_CASES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1000),
        ..ProptestConfig::default()
    })]

    #[test]
    fn fuzz_strict_roundtrip_and_idempotency(nb in arb_notebook()) {
        let opts = ConvertOptions::default();

        // 1. IR -> ipynb JSON -> py -> ipynb JSON -> IR
        let ipynb1 = emit_ipynb(&nb, &opts).expect("emit_ipynb").value;
        let py1 = ipynb_to_py(&ipynb1, &opts).expect("ipynb_to_py pass 1").value;
        let ipynb2 = py_to_ipynb(&py1, &opts).expect("py_to_ipynb pass 1").value;
        let rt_nb = parse_ipynb(&ipynb2, &opts).expect("parse_ipynb rt").value;

        prop_assert_eq!(nb.metadata, rt_nb.metadata);
        prop_assert_eq!(nb.cells.len(), rt_nb.cells.len());
        for (orig, after) in nb.cells.iter().zip(rt_nb.cells.iter()) {
            prop_assert_eq!(&orig.id, &after.id);
            prop_assert_eq!(orig.cell_type, after.cell_type);
            prop_assert_eq!(&orig.source, &after.source);
            prop_assert_eq!(&orig.metadata, &after.metadata);
        }

        // 2. Strict idempotency: py1 == py2
        let py2 = ipynb_to_py(&ipynb2, &opts).expect("ipynb_to_py pass 2").value;
        prop_assert_eq!(py1, py2);
    }
}
