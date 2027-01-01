#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo rustc --locked --release --target wasm32-unknown-unknown --lib -- \
  -C link-arg=-zstack-size=32768 -C link-arg=--max-memory=131072
cp "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/release/wasm_server_rust.wasm" server.wasm
