#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "==> Building arctic-wasm (wasm32-unknown-unknown --release)..."
RUSTFLAGS='--cfg getrandom_backend="wasm_js"' \
  cargo build -p arctic-wasm --target wasm32-unknown-unknown --release

WASM_FILE="target/wasm32-unknown-unknown/release/arctic_wasm.wasm"

echo "==> Generating Node/Electron WASM package..."
wasm-bindgen "$WASM_FILE" \
  --target nodejs \
  --out-dir packages/electron-bridge/wasm
printf '{"type":"commonjs"}\n' > packages/electron-bridge/wasm/package.json

echo "==> Generating Web/Bundler WASM package..."
wasm-bindgen "$WASM_FILE" \
  --target bundler \
  --out-dir packages/electron-bridge/wasm-bundler

echo "==> Done! Output sizes:"
ls -lh packages/electron-bridge/wasm/arctic_wasm_bg.wasm
