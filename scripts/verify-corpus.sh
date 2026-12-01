#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CORPUS_DIR="$ROOT_DIR/test-corpus"
mkdir -p "$CORPUS_DIR"

echo "==> Downloading real-world open-source Jupyter notebooks..."

# Shallow-clone a handful of famous public notebook repositories (sparse / fast)
clone_notebooks() {
  local name="$1"
  local url="$2"
  local dest="$CORPUS_DIR/$name"
  if [ ! -d "$dest" ]; then
    git clone --depth 1 --quiet "$url" "$dest" || echo "WARN: failed to clone $name"
  fi
}

clone_notebooks "PythonDataScienceHandbook" "https://github.com/jakevdp/PythonDataScienceHandbook.git"
clone_notebooks "handson-ml3" "https://github.com/ageron/handson-ml3.git"
clone_notebooks "nbformat-tests" "https://github.com/jupyter/nbformat.git"

echo "==> Building release arctic CLI..."
cd "$ROOT_DIR"
cargo build --release -p arctic-cli --quiet
ARCTIC_BIN="$ROOT_DIR/target/release/arctic"

PASS=0
FAIL=0
FAILED_LIST=""

while IFS= read -r -d '' nb; do
  if "$ARCTIC_BIN" verify "$nb" >/dev/null 2>&1; then
    PASS=$((PASS + 1))
  else
    FAIL=$((FAIL + 1))
    ERR=$("$ARCTIC_BIN" verify "$nb" 2>&1 || true)
    FAILED_LIST="${FAILED_LIST}\n  - ${nb#$CORPUS_DIR/}: ${ERR}"
  fi
done < <(find "$CORPUS_DIR" -name "*.ipynb" -not -path "*/.ipynb_checkpoints/*" -print0)

TOTAL=$((PASS + FAIL))
echo "==> Real-World Corpus Verification Complete: $PASS / $TOTAL passed ($FAIL failed)"
if [ "$FAIL" -gt 0 ]; then
  echo -e "Failures:$FAILED_LIST"
fi
