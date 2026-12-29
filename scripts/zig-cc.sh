#!/bin/sh
# The C compiler and linker that cargo and Porffor use for the target in ZIG_TARGET, such as
# x86_64-linux-gnu.2.28 or x86_64-linux-musl. Without a target it is the system's compiler, HOST_CC or
# HOST_CXX. With "c++" as the first argument it takes C++. CC_FLAGS goes to every call and CC_LIBS to
# every link.
language=cc host=${HOST_CC:-cc}
if [ "$1" = c++ ]; then language=c++ host=${HOST_CXX:-c++}; shift; fi
libs=$CC_LIBS
for arg; do
  shift
  case "$arg" in
    # The target and linker that cc and rustc name in their own spelling.
    --target=* | -fuse-ld=* | -B*/gcc-ld) continue ;;
    -c) libs= ;;
  esac
  set -- "$@" "$arg"
done
if [ -n "$ZIG_TARGET" ]; then
  set -- "${ZIG:-zig}" "$language" -target "$ZIG_TARGET" "$@"
else
  set -- "$host" "$@"
fi
# shellcheck disable=SC2086
exec "$@" $CC_FLAGS $libs
