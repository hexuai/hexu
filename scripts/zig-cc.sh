#!/bin/sh
# The C compiler and linker that cargo uses for the target in ZIG_TARGET, such as
# x86_64-linux-gnu.2.28. Drops the target and linker that cc and rustc name in their own spelling.
for arg; do
  shift
  case "$arg" in --target=* | -fuse-ld=* | -B*/gcc-ld) continue ;; esac
  set -- "$@" "$arg"
done
exec "${ZIG:-zig}" cc -target "$ZIG_TARGET" "$@"
