#!/bin/sh
set -eu
clang --target=wasm32 -std=c11 -Oz -Wall -Wextra -Werror -ffreestanding -nostdlib \
  -Wl,--no-entry,--export-memory,--max-memory=131072 -o ui.wasm counter.c
