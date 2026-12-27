#!/usr/bin/env bash
# Builds the component, checks and tests the package and packs wood-grain.zip (without tests).
set -euo pipefail
cd "$(dirname "$0")"
CLI="${SOLIDCRAFT_CLI:-solidcraft-cli}"
(cd crate && cargo test --quiet && cargo build --release --target wasm32-unknown-unknown)
wasm-tools component new crate/target/wasm32-unknown-unknown/release/wood_grain.wasm -o wood-grain/wood-grain.wasm
"$CLI" plugin check wood-grain
"$CLI" plugin test wood-grain --require-cases
SOLIDCRAFT_CLI="$CLI" node scripts/check-reuse.mjs wood-grain
rm -f wood-grain.zip
(cd wood-grain && zip -rq ../wood-grain.zip plugin.json wood-grain.wasm icons)
echo "done: wood-grain.zip"
