# Arctic Conversion Engine

A standalone, host-agnostic, bidirectional **`.ipynb` ↔ `.py`** conversion engine written in **Rust**, designed for high reliability and zero-dependency embedding in **Electron** (via WebAssembly), CLIs, and other runtimes.

## Workspace Layout

```text
crates/
├── arctic-core/   # Pure, zero-I/O conversion engine (IR, tolerant Python lexer, parsers, emitters, merger)
├── arctic-wasm/   # Thin wasm-bindgen adapter for Electron (Main, Renderer, or Worker threads) & Web
└── arctic-cli/    # Standalone CLI binary for local conversions, pipes, and round-trip testing
```

## Design Principles

- **Zero I/O in `arctic-core`:** Pure string/IR transforms with no filesystem or host assumptions.
- **Tolerant Lexing:** Stateful Python lexer tracks strings and comments so `# %%` inside multiline strings never corrupts cell boundaries, while tolerating IPython magics (`%`, `%%`, `!`) and work-in-progress syntax errors.
- **Structured Diagnostics:** Never silently drops data or crashes on messy notebooks—returns `EngineResult<T>` with typed `Diagnostic` entries.
- **Output-Preserving Merge:** `merge_py_into_ipynb` updates cell sources from `.py` while preserving execution outputs and markdown attachments from an existing `.ipynb`.

## Commands

```bash
# Check & test the workspace
cargo test

# Run the CLI
cargo run -p arctic-cli -- --help
```
