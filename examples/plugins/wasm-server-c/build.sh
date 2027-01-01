#!/bin/sh
set -eu
cd "$(dirname "$0")"
clang --target=wasm32 -std=c11 -Oz -ffreestanding -nostdlib -Wall -Wextra -Werror \
  -Wl,--no-entry,--export-memory,--strip-all,-z,stack-size=32768,--max-memory=131072 \
  -o server.wasm tally.c
