# Arctic Conversion Engine — Architecture

## 1. Goals & Core Invariants

Arctic Conversion Engine is a standalone, host-agnostic, bidirectional **`.ipynb` ↔ `.py`** conversion engine written in Rust.

1. **Zero I/O in `arctic-core`:** All core APIs are pure in-memory transformations (`&str` / `NotebookIR` → `EngineResult<T>`). No filesystem, network, or Electron dependencies.
2. **Deterministic Output:** Identical inputs + options produce byte-for-byte identical outputs (ideal for Git diffs and automated testing).
3. **Never Crash on Real-World Input:** Tolerate IPython magics, non-Python cell magics (`%%bash`, `%%sql`), work-in-progress syntax errors, and malformed metadata—returning structured `Diagnostic` items instead of panicking.
4. **Electron-First Distribution via WASM:** Compile `arctic-wasm` to WebAssembly so Electron runs it in Main, Renderer, or Worker Threads with zero native ABI rebuilds across Windows, macOS, and Linux.

---

## 2. High-Level System Architecture

```mermaid
flowchart TD
    subgraph Hosts["Host Adapters (Thin I/O Layer)"]
        WASM["arctic-wasm\n(Electron Main / Renderer / Worker)"]
        CLI["arctic-cli\n(stdin / stdout / files)"]
        FUTURE["Future Adapters\n(PyO3 / C-ABI / HTTP)"]
    end

    subgraph Core["arctic-core (Pure, Zero-I/O Rust Engine)"]
        NBFORMAT["nbformat crate\n(JSON <-> v4.5 + Quirks)"]
        IPYNB_B["ipynb_bridge\n(nbformat <-> IR + Diagnostics)"]
        PY_P["py::parser\n(Stateful Lexer -> IR)"]
        IR["Canonical NotebookIR\n(nbformat 4.5 + Diagnostics)"]
        MERGE["merge\n(Output & Attachment Sync)"]
        PY_E["py::emitter\n(IR -> Percent .py)"]
    end

    WASM --> Core
    CLI --> Core
    FUTURE --> Core

    NBFORMAT <--> IPYNB_B
    IPYNB_B <--> IR
    PY_P --> IR
    IR --> MERGE
    IR --> PY_E
    MERGE --> IPYNB_B
```

---

## 3. Module Layout (`crates/arctic-core/src/`)

```text
crates/arctic-core/src/
├── lib.rs             # Public agnostic API façade & EngineError
├── ir.rs              # NotebookIR, CellIR, Diagnostic, EngineResult, ConvertOptions
├── id.rs              # nbformat 4.5 cell ID validation & generation
├── normalize.rs       # BOM stripping, CRLF/LF normalization, source str <-> Vec<String>
├── ipynb_bridge.rs    # Thin adapter: nbformat::parse_notebook/serialize_notebook <-> NotebookIR
├── py/
│   ├── mod.rs
│   ├── lexer.rs       # Tolerant stateful Python lexer (tracks strings & comments)
│   ├── frontmatter.rs # Top-of-file `# --- ... # ---` YAML notebook metadata
│   ├── header.rs      # `# %%` cell header parser & emitter
│   ├── markdown.rs    # Bijective `# ` line commenting for markdown & raw cells
│   ├── magic.rs       # IPython magic (`%`, `%%`, `!`, `?`) detection & policy engine
│   ├── parser.rs      # Lexer stream -> NotebookIR
│   └── emitter.rs     # NotebookIR -> Percent-format `.py`
└── merge.rs           # Output- and attachment-preserving `.py` -> existing `.ipynb` merge
```

---

## 4. Deep Dive into Key Subsystems

### 4.1 Tolerant Stateful Python Lexer (`py/lexer.rs`)
Line-by-line regex parsers break whenever `# %%` appears inside a Python triple-quoted string (e.g., SQL templates, docstrings, test fixtures).

Instead, `arctic-core` uses a single-pass state machine over the `.py` source:

- **States:** `Normal`, `SingleQuote`, `DoubleQuote`, `TripleSingle`, `TripleDouble`, `LineComment`.
- **String rules:** Handles prefixes (`r`, `f`, `b`, `u`, `rf`, `rb`, etc.) and backslash escapes (`\"`, `\'`, `\\`).
- **Delimiter recognition:** A line is treated as a cell delimiter **only if**:
  1. The lexer is in `Normal` state at the start of the line (not inside a multiline string).
  2. `# %%` starts at **column 0** (indented `# %%` inside functions/classes is ignored as a normal comment).
- **Headers with an id always start a cell**, whatever came before, so unfinished code cannot take in later cells. A line inside a string that looks like one gets a `# ` on emit (`ESCAPED_MARKER_IN_STRING`).
- **Escapes:** inside code, every spelling of the marker (`# %%`, `#%%`, `#<tab>%%`) gets one more `# `. Inside Markdown, raw text and cell magics, a line starting with `%% ` is written `# \%% `.
- **Fixed key order:** metadata is sorted, so the same notebook always gives the same bytes.
- **Fault tolerance:** Does *not* require valid Python AST—magics (`%timeit`), shell lines (`!ls`), non-Python cells (`%%sql`), and syntax errors pass through cleanly.

### 4.2 Percent-Format Grammar (`py/frontmatter.rs`, `py/header.rs`, `py/markdown.rs`)

#### File Preamble & YAML Frontmatter
- Preserves optional shebang (`#!/usr/bin/env python3`) and PEP 263 encoding lines (`# -*- coding: utf-8 -*-`) above the frontmatter.
- Notebook-level metadata (`kernelspec`, `language_info`, custom keys) is stored in a YAML comment block when `metadataPolicy == All`:
  ```python
  # ---
  # jupyter:
  #   kernelspec:
  #     display_name: Python 3
  #     language: python
  #     name: python3
  # ---
  ```

#### Cell Header Syntax
```text
# %% [cell_type] [optional title] [optional metadata]
```
- **Cell types:** omitted → `code`, `[markdown]` → `markdown`, `[raw]` → `raw`.
- **Interoperability:**
  - **Parser accepts both** JSON metadata (`# %% {"id": "c1", "tags": ["parameters"]}`) and Jupytext-style `key=value` attributes (`# %% id="c1" tags=["parameters"]`) so existing Jupytext / VS Code scripts import seamlessly.
  - **Emitter outputs** canonical JSON metadata on the header line (omitted when empty or when `metadataPolicy == None`).
  - Malformed header JSON emits a `Warning` diagnostic (`MALFORMED_CELL_META`) and falls back gracefully rather than aborting.

#### Markdown & Raw Cell Bijection
Line commenting is strictly reversible:
- **Emit:** `""` → `"#"`, non-empty `line` → `"# " + line`
- **Parse:** `"#"` or `"# "` → `""`, `"# " + rest` → `rest`, `"#" + rest` → `rest`

Example: `# Heading` → `# # Heading` → `# Heading`. Empty lines survive round-trips intact.

### 4.3 IPython Magic & Shell Handling (`py/magic.rs`)
Detects:
- **Cell magics:** First non-empty line starts with `%%` (e.g., `%%bash`, `%%time`). Applies to the whole cell.
- **Line magics:** Line starts with `%` (e.g., `%matplotlib inline`).
- **Shell commands:** Line starts with `!` or `!!` (e.g., `!pip install numpy`).
- **Help/Introspection:** `?obj`, `obj?`, `obj??`.

Controlled explicitly by `ConvertOptions.magic_policy`:
| Policy | `.ipynb` → `.py` | `.py` → `.ipynb` | Use Case |
| :--- | :--- | :--- | :--- |
| `Comment` *(default)* | Comments out magic lines (`# %...`, whole cell for `%%...`) | Restores commented magics back to active magics | Valid Python for linters + lossless round-trip |
| `Preserve` | Emits verbatim | Preserves verbatim | IPython-aware editors |
| `Strip` | Removes magic/shell lines + emits `Info` diagnostic | N/A | Clean production `.py` export |
| `Ipython` | Rewrites to `get_ipython().run_line_magic(...)` / `.system(...)` | Preserves as code | `nbconvert`-compatible execution |

### 4.4 Cell IDs (`id.rs`)
- Validates nbformat 4.5 constraints: `1..=64` chars, `[a-zA-Z0-9-_]`, unique within a notebook.
- Missing or duplicate IDs are auto-repaired (with a `Diagnostic` warning) using deterministic hash-based IDs (derived from cell index + content) so repeated conversions of a plain `.py` file remain deterministic.

### 4.5 Output-Preserving Merge (`merge.rs`)
When syncing an edited `.py` back into an existing `.ipynb`:
1. Parse `.py` → `new_nb`, parse existing `.ipynb` → `old_nb`.
2. Match each cell in `new_nb` to a cell in `old_nb`:
   - **Pass 1:** Exact `cell.id` match.
   - **Pass 2:** Exact normalized `source` hash match (for cells whose IDs were stripped or regenerated, consuming each old cell at most once).
3. Copy `outputs`, `execution_count`, and `attachments` from the matched old cell (optionally clearing stale code outputs if `source` changed and `clearOutputsOnChange` is enabled).
4. Merge notebook-level `metadata` when the `.py` file omitted frontmatter.

---

## 5. Electron Integration Pattern

```text
Electron Renderer (UI)
       │  ipcRenderer.invoke('arctic:convert', payload)
       ▼
Electron Main Process
       │  postMessage(payload)
       ▼
Node Worker Thread (loads arctic-wasm)
       │  sub-ms WASM execution (never blocks UI or Main event loop)
       ▼
EngineResult<string> { value, diagnostics }
```

- **Zero native rebuilds:** WASM runs identically across Windows, macOS (Intel & Apple Silicon), and Linux.
- **Diagnostics in UI:** Warnings (e.g., auto-generated cell IDs, stripped magics, malformed metadata) surface directly in the Electron UI without failing the save/export.

---

## 6. Verification Strategy

1. **Unit Tests:** Lexer edge cases (`# %%` inside `"""`, raw strings `r"..."`, escaped quotes), header grammar, markdown bijection, magic policies, merge matching.
2. **Round-Trip Invariants:**
   - `ipynb → py → ipynb` equals original (modulo outputs when not merging).
   - `py → ipynb → py` is **idempotent** (`pass1 == pass2`).
3. **Real-World Fixture Corpus:** Notebooks with mixed CRLF/LF, UTF-8 BOM, empty cells, syntax errors, `%%sql`/`%%bash`, embedded base64 attachments, and Papermill tags.
