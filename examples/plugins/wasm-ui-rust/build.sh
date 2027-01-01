#!/bin/sh
set -eu
rustc --edition=2024 --target=wasm32-unknown-unknown --crate-type=cdylib \
  -C opt-level=z -C panic=abort -C lto -C link-arg=-zstack-size=32768 \
  -C link-arg=--max-memory=131072 -o ui.wasm counter.rs
