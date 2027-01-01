#!/bin/sh
set -eu
cargo rustc --locked --release --target wasm32-unknown-unknown --lib -- -C link-arg=--max-memory=4194304
cp target/wasm32-unknown-unknown/release/wasm_counter.wasm wasm_counter.wasm
