#!/bin/bash
# Builds TurboPaseo.app for this Mac. TPUI_PROFILE names another cargo profile, and TPUI_ARCHS the
# processors to build for, such as "arm64 x86_64".
set -euo pipefail
cd "$(dirname "$0")/.."
target="${CARGO_TARGET_DIR:-target}"
profile="${TPUI_PROFILE:-bench-fast}"
out="$target/$profile"
bundle="$out/TurboPaseo.app"
icons="$out/TurboPaseo.iconset"
export MACOSX_DEPLOYMENT_TARGET=13.0
rm -rf "$bundle"
mkdir -p "$bundle/Contents/"{Resources,MacOS} "$icons"
slices=()
for arch in ${TPUI_ARCHS:-$(uname -m)}; do
    cpu="${arch/arm64/aarch64}"
    prefix="${TPUI_GHOSTTY_PREFIX:-$(cd ../.. && pwd)/builds/ghostty-vt-$cpu}"
    if [[ -z "${TPUI_GHOSTTY_PREFIX:-}" ]]; then
        make -C ../.. tpui-ghostty TPUI_GHOSTTY_DIR="ghostty-vt-$cpu" \
            TPUI_ZIG_TARGET="$cpu-macos.$MACOSX_DEPLOYMENT_TARGET"
    fi
    TPUI_GHOSTTY_PREFIX="$prefix" cargo build --locked --profile "$profile" \
        --target "$cpu-apple-darwin" --example tpui_appkit
    swiftc -swift-version 6 -O -target "$arch-apple-macos$MACOSX_DEPLOYMENT_TARGET" \
        -import-objc-header macos/Bridge.h macos/main.swift \
        "$target/$cpu-apple-darwin/$profile/examples/libtpui_appkit.a" -o "$out/TPUI-$arch" \
        -Xlinker -dead_strip \
        -framework CoreText -framework OpenGL -framework ApplicationServices \
        -framework CoreVideo -framework Carbon -framework QuartzCore -framework Metal \
        -framework AudioToolbox -framework AVFoundation -framework IOKit \
        -framework CoreFoundation -framework Foundation -framework UserNotifications -liconv
    slices+=("$out/TPUI-$arch")
done
lipo -create "${slices[@]}" -output "$bundle/Contents/MacOS/TPUI"
if [[ $profile == release ]]; then strip -S "$bundle/Contents/MacOS/TPUI"; fi
cp macos/Info.plist "$bundle/Contents/"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
plutil -replace CFBundleShortVersionString -string "$version" "$bundle/Contents/Info.plist"
plutil -replace CFBundleVersion -string "$version" "$bundle/Contents/Info.plist"
plutil -replace LSMinimumSystemVersion -string "$MACOSX_DEPLOYMENT_TARGET" "$bundle/Contents/Info.plist"
cp ../ghostty/LICENSE "$bundle/Contents/Resources/libghostty-vt-LICENSE"
for size in 16 32 128 256 512; do
    for scale in 1 2; do
        suffix=""
        if [[ $scale == 2 ]]; then suffix=@2x; fi
        name="$icons/icon_${size}x${size}$suffix.png"
        pixels=$((size * scale))
        original="assets/icons/${pixels}x${pixels}/tpui.png"
        if [[ -f $original ]]; then
            cp "$original" "$name"
        else
            sips -Z "$pixels" assets/icons/512x512/tpui.png --out "$name" >/dev/null
        fi
    done
done
iconutil -c icns "$icons" -o "$bundle/Contents/Resources/TPUI.icns"
codesign --force --sign - "$bundle"
codesign --verify --strict "$bundle"
echo "$bundle"
