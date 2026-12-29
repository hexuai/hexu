#!/bin/sh
# The C compiler and linker that cargo and Porffor use for the target in ZIG_TARGET, such as
# x86_64-linux-gnu.2.28 or x86_64-linux-musl. With "c++" as the first argument it is the C++ one.
# ZIG_CFLAGS goes to every call and ZIG_LIBS to every link.
language=cc
if [ "$1" = c++ ]; then language=c++; shift; fi
libs=$ZIG_LIBS
for arg; do
  shift
  case "$arg" in
    # The target and linker that cc and rustc name in their own spelling.
    --target=* | -fuse-ld=* | -B*/gcc-ld) continue ;;
    -c) libs= ;;
  esac
  set -- "$@" "$arg"
done
# shellcheck disable=SC2086
exec "${ZIG:-zig}" "$language" -target "$ZIG_TARGET" $ZIG_CFLAGS "$@" $libs
