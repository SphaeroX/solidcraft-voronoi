#!/bin/sh
# builds the wasm component and the manifest; usage: sh build.sh [TARGETDIR] (relative to this folder)
# needs: Rust with the target wasm32-unknown-unknown, wasm-tools, Python 3
set -e
cd "$(dirname "$0")"
T="${1:-target}"
# no local paths (user name) in the published file
H="${CARGO_HOME:-$HOME/.cargo}"; command -v cygpath >/dev/null && H="$(cygpath -w "$H")"
W="$(pwd)"; command -v cygpath >/dev/null && W="$(cygpath -w "$W")"
SEP="$(printf '\037')"
CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$H=cargo${SEP}--remap-path-prefix=$W=src" CARGO_TARGET_DIR="$T" \
  cargo build --release --target wasm32-unknown-unknown -q
wasm-tools component new "$T/wasm32-unknown-unknown/release/voronoi_plugin.wasm" -o package/voronoi/voronoi.wasm
"${PYTHON:-$(command -v python || command -v python3)}" gen_manifest.py
