#!/usr/bin/env bash
set -euo pipefail

product=${1:?Pass tp or tpui}
target=${2:?Pass aarch64-apple-darwin or x86_64-apple-darwin}
profile=${3:-release}
case "$target" in
    aarch64-apple-darwin) cpu=aarch64; arch=arm64 ;;
    x86_64-apple-darwin) cpu=x86_64; arch=x86_64 ;;
    *) echo "Unsupported macOS target: $target" >&2; exit 2 ;;
esac

cd "$(dirname "$0")/../../.."
root=$PWD
case "$product" in
    tp) manifest=src/tp/Cargo.toml; owners=() ;;
    tpui)
        manifest=native/tpui/Cargo.toml
        owners=(
            --owner NSApp=AppKit
            --owner UCKeyTranslate=CoreServices
            --owner CGDisplayCreateUUIDFromDisplayID=ColorSync
            --owner CGDisplayGetDisplayIDFromUUID=ColorSync
        )
        # Some objc2 bindings appear under Foundation but belong to libobjc.
        for symbol in \
            class_addIvar class_addMethod class_addProtocol class_getClassMethod \
            class_getInstanceMethod class_getInstanceVariable class_getName \
            class_getSuperclass class_isMetaClass class_respondsToSelector ivar_getOffset \
            method_getImplementation method_getName method_getTypeEncoding method_setImplementation \
            objc_alloc objc_allocateClassPair objc_autoreleaseReturnValue objc_copyWeak \
            objc_destroyWeak objc_disposeClassPair objc_getAssociatedObject objc_getProtocol \
            objc_initWeak objc_loadWeakRetained objc_msgSendSuper objc_registerClassPair \
            objc_release objc_retain objc_retainAutoreleasedReturnValue objc_setAssociatedObject \
            object_getClass object_setClass protocol_copyMethodDescriptionList protocol_getName \
            sel_getName; do
            owners+=(--owner "$symbol=objc")
        done
        ;;
    *) echo "Unsupported product: $product" >&2; exit 2 ;;
esac

export ZIG=${ZIG:-zig}
if [[ $("$ZIG" version) != 0.17.1 ]]; then
    echo 'Use Zig 0.17.1 for the Darwin headers and libSystem declarations' >&2
    exit 2
fi
zig_lib=$("$ZIG" env | sed -n 's/^    \.lib_dir = "\([^"]*\)",$/\1/p')
libsystem="$zig_lib/libc/darwin/libSystem.tbd"
test -s "$libsystem"

export MACOSX_DEPLOYMENT_TARGET=13.0 ZIG_TARGET="$cpu-macos.13.0"
unset SDKROOT
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$root/builds/macos-cross/$product}
mkdir -p "$CARGO_TARGET_DIR"
tools="$(cd "$CARGO_TARGET_DIR" && pwd)/tools/$target"
mkdir -p "$tools/include"

# Reuse the PeaceCraft parser and stub generator with its matching fixture headers.
stub_source=https://raw.githubusercontent.com/maci0/peacecraft3/197c8d8365c0fb75dadfe0cc5971b19406fe77ff/tools/apple-stubs
download() {
    local file=$1 checksum=$2
    if [[ ! -f "$tools/$file" ]]; then
        curl -fsSL --retry 3 "$stub_source/$file" -o "$tools/$file.tmp"
        mv "$tools/$file.tmp" "$tools/$file"
    fi
    printf '%s  %s\n' "$checksum" "$tools/$file" | sha256sum --check
}
download apple_stubs.py 849f45beeac2f0dd91e064b55e4d9cd952646c1389ef080adb06b0a0871e77d2
download include/assert.h a9756802e5eb04f7873e26ad031a834206035a3e7637932741b4b67f646d6b52
download include/string.h f435df8bae793efd6cfd6b85d55ffca7d0fb0b24bdff06f13fe8bebaf5261051

cargo fetch --locked --target "$target" --manifest-path "$manifest"
if [[ "$product" == tpui ]]; then
    if [[ -z "${TPUI_GHOSTTY_PREFIX:-}" ]]; then
        make tpui-ghostty TPUI_GHOSTTY_DIR="ghostty-vt-$cpu" TPUI_ZIG_TARGET="$ZIG_TARGET"
    fi
    ghostty=$(cd "${TPUI_GHOSTTY_PREFIX:-$root/builds/ghostty-vt-$cpu}" && pwd)
    export TPUI_GHOSTTY_PREFIX="$tools/ghostty"
    mkdir -p "$TPUI_GHOSTTY_PREFIX/lib"
    ln -sfn "$ghostty/include" "$TPUI_GHOSTTY_PREFIX/include"
    (
        cd "$TPUI_GHOSTTY_PREFIX/lib"
        cp "$ghostty/lib/libghostty-vt.a" libghostty-vt.a.tmp
        llvm-ar x libghostty-vt.a.tmp compiler_rt.o
        # Ghostty provides its own memset. Keep compiler-rt's copy as a weak fallback.
        llvm-objcopy --weaken-symbol _memset compiler_rt.o
        llvm-ar rcs libghostty-vt.a.tmp compiler_rt.o
        rm compiler_rt.o
        if cmp -s libghostty-vt.a.tmp libghostty-vt.a; then
            rm libghostty-vt.a.tmp
        else
            mv libghostty-vt.a.tmp libghostty-vt.a
        fi
    )
fi
sdk="$tools/stubs"
python3 "$tools/apple_stubs.py" generate --arch "$arch" --out "$sdk" --libsystem "$libsystem" \
    --cargo-manifest "$manifest" "${owners[@]}"
TP_DARWIN_STUBS_SHA256=$(find "$sdk" -type f -name '*.tbd' -print0 | sort -z | xargs -0 sha256sum | sha256sum)
export TP_DARWIN_STUBS_SHA256

# Rust's linker sees the generated stubs. Zig compiles against its bundled Darwin headers.
export TPUI_ZIG_CC="$root/scripts/zig-cc.sh"
cat > "$tools/zig-cc" <<'WRAPPER'
#!/bin/sh
unset SDKROOT
case "${0##*/}" in zig-cxx) set -- c++ "$@" ;; esac
exec "$TPUI_ZIG_CC" "$@"
WRAPPER
chmod +x "$tools/zig-cc"
ln -sfn zig-cc "$tools/zig-cxx"
env_target=${target//-/_}
export "CC_$env_target=$tools/zig-cc"
export "CXX_$env_target=$tools/zig-cxx"
export "AR_$env_target=llvm-ar"
# Zig enables C sanitizer checks in debug builds. Use traps with the standalone Rust linker.
export "CFLAGS_$env_target=-fsanitize-trap=undefined"
export "CXXFLAGS_$env_target=-fsanitize-trap=undefined"
export "CARGO_TARGET_${env_target^^}_LINKER=rust-lld"
export "CARGO_TARGET_${env_target^^}_RUSTFLAGS=-C linker-flavor=ld64.lld"
export SDKROOT=$sdk
cargo build --locked --manifest-path "$manifest" --target "$target" --profile "$profile" --bin "$product"
output=$profile
if [[ "$profile" == dev ]]; then output=debug; fi
python3 "$tools/apple_stubs.py" check "$CARGO_TARGET_DIR/$target/$output/$product" --stubs "$sdk"
