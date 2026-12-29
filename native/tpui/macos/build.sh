#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
profile="${TPUI_PROFILE:-bench-fast}"
out="${CARGO_TARGET_DIR:-target}/$profile"
bundle="$out/TPUI.app"
icons="$out/TPUI.iconset"
mkdir -p "$bundle/Contents/"{Resources,MacOS} "$icons"
make -C ../.. tpui-ghostty
export TPUI_GHOSTTY_PREFIX="${TPUI_GHOSTTY_PREFIX:-$(cd ../.. && pwd)/builds/ghostty-vt}"
cargo build --locked --profile "$profile" --example tpui_appkit
swiftc -swift-version 6 -O -import-objc-header macos/Bridge.h macos/main.swift \
    "$out/examples/libtpui_appkit.a" -o "$bundle/Contents/MacOS/TPUI" \
    -framework CoreText -framework OpenGL -framework ApplicationServices \
    -framework CoreVideo -framework Carbon -framework QuartzCore -framework Metal \
    -framework AudioToolbox -framework AVFoundation -liconv
cp macos/Info.plist "$bundle/Contents/"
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
