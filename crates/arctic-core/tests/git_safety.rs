//! What a notebook's Git history depends on: cells never merge, split or change
//! without being asked to, and the same notebook always gives the same bytes.
use arctic_core::{
    ipynb_to_py, merge_py_into_ipynb, parse_ipynb, parse_py, py_to_ipynb, verify_roundtrip,
    ConvertOptions, MagicPolicy,
};
use serde_json::{json, Value};

fn opts() -> ConvertOptions {
    ConvertOptions::default()
}

fn notebook(cells: &[(&str, &str)]) -> String {
    let cells: Vec<Value> = cells
        .iter()
        .enumerate()
        .map(|(i, (kind, source))| {
            let mut c = json!({"cell_type": kind, "id": format!("c{i}"), "metadata": {}, "source": source});
            if *kind == "code" {
                c["outputs"] = json!([]);
                c["execution_count"] = Value::Null;
            }
            c
        })
        .collect();
    json!({"cells": cells, "metadata": {}, "nbformat": 4, "nbformat_minor": 5}).to_string()
}

fn sources(ipynb: &str) -> Vec<String> {
    parse_ipynb(ipynb, &opts()).unwrap().value.cells.into_iter().map(|c| c.source).collect()
}

/// There and back, between two other cells, and stable the second time.
fn survives(kind: &str, source: &str) {
    let nb = notebook(&[("code", "FIRST = 1"), (kind, source), ("markdown", "M"), ("code", "LAST = 1")]);
    let py = ipynb_to_py(&nb, &opts()).unwrap().value;
    let back = py_to_ipynb(&py, &opts()).unwrap().value;
    assert_eq!(sources(&back), vec!["FIRST = 1", source, "M", "LAST = 1"], "{kind} {source:?} as\n{py}");
    assert_eq!(ipynb_to_py(&back, &opts()).unwrap().value, py, "not stable: {source:?}");
    assert!(verify_roundtrip(&nb, &opts()).unwrap().value.ok);
}

#[test]
fn format_specs_are_not_comments_or_strings() {
    for s in [
        r##"print(f"{n:#x}")"##, r##"f'{s:#>10}'"##, r#"f"{x:'>10}""#, r#"f"{now:%H:%M}""#, "f\"\"\"{n:#x}\n# %% no\n\"\"\"",
        r#"f"{x:{w}.{p}}""#, r##"f"{x:{w:#x}}""##, r#"f"{d['a']:>{len("ab")}}""#, r#"f"{(lambda q: q)(1)}""#, r#"f"{a != b}""#,
        r#"f"{ {'k': 1}['k'] }""#, r#"f"{xs[1:2]}""#, r#"f"{x!r:^20}""#, "f\"{\n  x  # why\n}\"",
        "t\"{n:#x}\"", "tr'{n:#x}'",
    ] {
        survives("code", s);
        // And the marker after it is seen even where headers carry no id
        let py = format!("# %%\n{s}\n\n# %%\nLAST = 1\n");
        assert_eq!(parse_py(&py, &opts()).unwrap().value.cells.len(), 2, "{s}");
    }
}

#[test]
fn unfinished_code_keeps_to_its_own_cell() {
    for s in [
        "x = '''abc", "def f():\n    \"\"\"doc\n    return 1", "f\"{x", "print(f\"total {a\"", "f = !echo '''", "!echo '''", "%env X='''",
        "x = 'abc \\", "f'''{", "s = \"\"\"\n# %% plain marker in it", "f\"{x:", "f'{x:\"",
    ] {
        survives("code", s);
    }
    // Two of them, or one before a docstring, balance each other out
    let nb = notebook(&[("code", "a = '''x"), ("code", "b = 1"), ("code", "c = '''y"), ("code", "d = '''z'''")]);
    let py = ipynb_to_py(&nb, &opts()).unwrap().value;
    assert_eq!(sources(&py_to_ipynb(&py, &opts()).unwrap().value), vec!["a = '''x", "b = 1", "c = '''y", "d = '''z'''"]);
}

#[test]
fn every_spelling_of_the_marker_is_kept_inside_a_cell() {
    for s in [
        "#%%", "#  %%", "#\t%%", "x=1\n#%% Load data\ny=2", "#%%[markdown]", "# %%", "# # %%", "# #%%", "# # #\t%% x", "#%%bash\necho",
        "# %% {\"id\":\"c0\"}", "s = '''\n# %% {\"id\":\"c0\"}\n'''", "s = '''\n# # %% {\"id\":\"c0\"}\n# %% [raw] {\"id\":\"c9\"}\n'''",
        "s = '''\n# %%\n#%% x\n'''", "#%% id=\"c0\"", "s='''\n# %% id=\"c0\"\n'''",
    ] {
        survives("code", s);
    }
}

#[test]
fn text_and_magic_cells_may_hold_lines_with_two_percent_signs() {
    for s in ["%% a comment", "```mermaid\n%% note\ngraph TD\n```", "%%", "  %% x", "\\%% x", "\\\\%%", "%%[markdown]", "%% {\"id\":\"c0\"}", "\t%%"] {
        survives("markdown", s);
        survives("raw", s);
        survives("code", &format!("%%latex\n{s}\nend"));
        survives("code", &format!("# %%latex\n{s}"));
        survives("code", &format!("x = 1\n{s}"));
    }
}

#[test]
fn the_same_notebook_always_gives_the_same_bytes() {
    let nb = json!({"cells": [{"cell_type": "code", "id": "a", "source": "x", "execution_count": null,
        "metadata": {"zeta": 1, "alpha": 2, "mid": {"y": 1, "x": {"q": 1, "b": 2}}, "jupyter": {"z": 1, "a": 2}, "beta": 3},
        "outputs": [{"output_type": "display_data", "metadata": {"z": 1, "a": {"c": 1, "b": 2}}, "data": {"text/plain": "x", "text/html": "y", "application/json": {"z": 1, "a": 2}, "image/png": "AA"}}]}],
        "metadata": {"z": 1, "a": 2, "m": {"q": 1, "b": 2}, "k": 3, "kernelspec": {"name": "n", "display_name": "d", "zz": 1, "aa": 2, "mm": 3}}, "nbformat": 4, "nbformat_minor": 5}).to_string();
    let first = ipynb_to_py(&nb, &opts()).unwrap().value;
    let merged = merge_py_into_ipynb(&first, &nb, &opts()).unwrap().value;
    for _ in 0..40 {
        assert_eq!(ipynb_to_py(&nb, &opts()).unwrap().value, first);
        assert_eq!(merge_py_into_ipynb(&first, &nb, &opts()).unwrap().value, merged);
    }
    assert!(first.contains(r#"{"id":"a","alpha":2,"beta":3,"#), "{first}");
}

#[test]
fn the_order_the_keys_were_in_does_not_matter() {
    let make = |meta: &str| format!(r#"{{"cells":[{{"cell_type":"markdown","id":"a","source":"x","metadata":{meta}}}],"metadata":{{}},"nbformat":4,"nbformat_minor":5}}"#);
    let a = ipynb_to_py(&make(r#"{"p":{"x":1,"y":2},"o":1}"#), &opts()).unwrap().value;
    let b = ipynb_to_py(&make(r#"{"o":1,"p":{"y":2,"x":1}}"#), &opts()).unwrap().value;
    assert_eq!(a, b);
}

#[test]
fn colab_ids_in_metadata_are_not_the_cells_id() {
    let nb = json!({"cells": [{"cell_type": "markdown", "id": "real", "source": "x", "metadata": {"id": "colab", "tags": ["t"]}}], "metadata": {}, "nbformat": 4, "nbformat_minor": 5}).to_string();
    let back = py_to_ipynb(&ipynb_to_py(&nb, &opts()).unwrap().value, &opts()).unwrap().value;
    let cell = &parse_ipynb(&back, &opts()).unwrap().value.cells[0];
    assert_eq!(cell.id, "real");
    assert_eq!(cell.metadata.get("id"), Some(&json!("colab")));
}

#[test]
fn a_slightly_wrong_notebook_is_repaired_and_said_so() {
    let code = |id: &str, meta: Value| json!({"cell_type": "code", "id": id, "metadata": meta, "source": "x = 1", "outputs": [], "execution_count": null});
    let with = |cells: Value, meta: Value| json!({"cells": cells, "metadata": meta, "nbformat": 4, "nbformat_minor": 5});
    let cases = [
        (with(json!([code("a", json!({"tags": "bad", "keep": 1}))]), json!({})), "SANITIZED_METADATA"),
        (with(json!([code("a", json!({"collapsed": "no", "keep": 1}))]), json!({})), "SANITIZED_METADATA"),
        (with(json!([code("a.b", json!({"keep": 1}))]), json!({})), "REPAIRED_CELL_ID"),
        (with(json!([code("a", json!({"keep": 1})), code("a", json!({}))]), json!({})), "REPAIRED_CELL_ID"),
        (with(json!([code("a", json!({"keep": 1}))]), json!({"kernelspec": {"display_name": "P"}, "x": 1})), "SANITIZED_METADATA"),
        (with(json!([code("a", json!({"keep": 1}))]), json!({"authors": "me", "x": 1})), "SANITIZED_METADATA"),
        (with(json!([{"cell_type": "code", "id": "a", "source": "x = 1", "metadata": {"keep": 1}}]), json!({})), "REPAIRED_CELL"),
        (with(json!([{"cell_type": "code", "id": "a", "source": "x = 1", "outputs": [], "execution_count": null}, code("k", json!({"keep": 1}))]), json!({})), "REPAIRED_CELL"),
    ];
    for (nb, code) in cases {
        let r = parse_ipynb(&nb.to_string(), &opts()).unwrap_or_else(|e| panic!("{code}: {e} for {nb}"));
        assert!(r.diagnostics.iter().any(|d| d.code == code), "{code} not in {:?}", r.diagnostics);
        assert!(r.value.cells.iter().all(|c| c.source == "x = 1"));
        assert!(r.value.cells.iter().any(|c| c.metadata.get("keep") == Some(&json!(1))), "{nb}");
        let ids: std::collections::HashSet<_> = r.value.cells.iter().map(|c| &c.id).collect();
        assert_eq!(ids.len(), r.value.cells.len());
    }
    // What is no notebook at all is still refused
    for bad in [r#"{"cells":[{"cell_type":"heading","id":"h","metadata":{},"source":"x"}],"metadata":{},"nbformat":4,"nbformat_minor":5}"#, r#"{"cells":3,"metadata":{},"nbformat":4,"nbformat_minor":5}"#] {
        assert!(parse_ipynb(bad, &opts()).is_err());
    }
}

#[test]
fn a_bad_tag_in_a_header_does_not_refuse_the_file() {
    let r = py_to_ipynb("# %% {\"id\":\"a\",\"tags\":\"oops\",\"keep\":1}\nx = 1\n", &opts()).unwrap();
    assert!(r.diagnostics.iter().any(|d| d.code == "SANITIZED_METADATA"));
    let cell = &parse_ipynb(&r.value, &opts()).unwrap().value.cells[0];
    assert_eq!((cell.source.as_str(), cell.metadata.get("keep")), ("x = 1", Some(&json!(1))));
}

fn old() -> String {
    json!({"cells": [
        {"cell_type": "code", "id": "a", "metadata": {"tags": ["t"], "host": {"ran": 1}, "other": 2}, "source": "x = 1", "execution_count": 1, "outputs": [{"output_type": "stream", "name": "stdout", "text": "A"}]},
        {"cell_type": "markdown", "id": "m", "metadata": {}, "source": "![i](attachment:p.png)", "attachments": {"p.png": {"image/png": "AAAA"}}},
        {"cell_type": "raw", "id": "r", "metadata": {}, "source": "raw", "attachments": {"q": {"text/plain": "z"}}}],
        "metadata": {}, "nbformat": 4, "nbformat_minor": 5}).to_string()
}

#[test]
fn merge_takes_metadata_from_the_py_and_keeps_what_the_host_owns() {
    let keep = ConvertOptions { preserve_metadata_keys: vec!["host".into()], ..opts() };
    let py = "# %% {\"id\":\"a\",\"tags\":[\"new\"]}\nx = 2\n";
    let cell = |py: &str, o: &ConvertOptions| parse_ipynb(&merge_py_into_ipynb(py, &old(), o).unwrap().value, &opts()).unwrap().value.cells.remove(0);
    let c = cell(py, &keep);
    assert_eq!(serde_json::to_value(&c.metadata).unwrap(), json!({"tags": ["new"], "host": {"ran": 1}}));
    assert_eq!(c.outputs.unwrap().len(), 1);
    // All taken away in the .py means taken away
    assert_eq!(serde_json::to_value(cell("# %% {\"id\":\"a\"}\nx = 1\n", &keep).metadata).unwrap(), json!({"host": {"ran": 1}}));
    // A header that says nothing takes nothing away
    assert_eq!(cell("# %%\nx = 1\n", &keep).metadata.len(), 3);
}

#[test]
fn attachments_live_through_a_merge_and_travel_when_asked() {
    let py = ipynb_to_py(&old(), &opts()).unwrap().value;
    assert!(!py.contains("AAAA"));
    let merged = parse_ipynb(&merge_py_into_ipynb(&py, &old(), &opts()).unwrap().value, &opts()).unwrap().value;
    assert!(merged.cells[1].attachments.is_some());
    assert!(merged.cells[2].attachments.is_some(), "raw cells have them too");
    let embed = ConvertOptions { embed_attachments: true, ..opts() };
    let py = ipynb_to_py(&old(), &embed).unwrap().value;
    let fresh = parse_ipynb(&py_to_ipynb(&py, &opts()).unwrap().value, &opts()).unwrap().value;
    assert_eq!(serde_json::to_value(&fresh.cells[1].attachments).unwrap(), json!({"p.png": {"image/png": "AAAA"}}));
    assert_eq!(serde_json::to_value(&fresh.cells[2].attachments).unwrap(), json!({"q": {"text/plain": "z"}}));
    assert!(fresh.cells[1].metadata.is_empty());
}

#[test]
fn verify_looks_at_metadata_and_forgives_line_endings() {
    let crlf = notebook(&[("code", "x=1\r\ny=2")]);
    assert!(verify_roundtrip(&crlf, &opts()).unwrap().value.ok);
    let nb = json!({"cells": [{"cell_type": "markdown", "id": "a", "source": "x", "metadata": {"arctic_attachments": {"n": 1}, "deep": [1, {"b": null}]}}], "metadata": {"t": "a: b\n---\n#x", "n": 1.5}, "nbformat": 4, "nbformat_minor": 5}).to_string();
    let r = verify_roundtrip(&nb, &opts()).unwrap().value;
    let back = parse_ipynb(&py_to_ipynb(&ipynb_to_py(&nb, &opts()).unwrap().value, &opts()).unwrap().value, &opts()).unwrap().value;
    let same = back.metadata == parse_ipynb(&nb, &opts()).unwrap().value.metadata && back.cells[0].metadata.get("deep").is_some() && back.cells[0].metadata.get("arctic_attachments").is_some();
    assert_eq!(r.ok, same);
    assert!(r.ok, "{:?}", back);
}

#[test]
fn other_policies_still_work() {
    for p in [MagicPolicy::Preserve, MagicPolicy::Ipython, MagicPolicy::Strip] {
        let o = ConvertOptions { magic_policy: p, ..opts() };
        let nb = notebook(&[("code", "%%bash\necho"), ("code", "x = 1"), ("markdown", "%% m")]);
        let py = ipynb_to_py(&nb, &o).unwrap().value;
        assert_eq!(py_to_ipynb(&py, &o).map(|b| sources(&b.value).len()).unwrap(), 3, "{py}");
    }
}
