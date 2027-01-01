#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
tree=builds/hexu-ui/tree
install -Dm755 hexu-ui-linux-x64 "$tree/bin/hexu-ui"
install -Dm644 assets/hexu.desktop -t "$tree/share/applications"
install -Dm644 hexu-ui-linux-x64-licenses.txt "$tree/share/licenses/hexu-ui/hexu-ui-licenses.txt"
for size in 16 32 48 64 128 256 512; do
  install -Dm644 "assets/icons/${size}x$size/hexu.png" -t "$tree/share/icons/hicolor/${size}x$size/apps"
done

mkdir -p dist
asset="dist/hexu-ui-linux-x64.$1"
case "$1" in
  AppImage)
    read -r digest url < <(grep '/runtime-x86_64$' linux/parts.sha256)
    stage=$(mktemp -d)
    trap 'rm -rf "$stage"' EXIT
    curl -fsSL --retry 3 "$url" -o "$stage/runtime"
    echo "$digest  $stage/runtime" | sha256sum -c -
    mkdir "$stage/AppDir"
    cp -a "$tree" "$stage/AppDir/usr"
    cp assets/hexu.desktop assets/icons/256x256/hexu.png "$stage/AppDir/"
    ln -s hexu.png "$stage/AppDir/.DirIcon"
    ln -s usr/bin/hexu-ui "$stage/AppDir/AppRun"
    mksquashfs "$stage/AppDir" "$stage/fs" -root-owned -noappend -comp zstd -b 1M -quiet -no-progress
    cat "$stage/runtime" "$stage/fs" > "$asset"
    chmod 755 "$asset"
    test "$(APPIMAGE_EXTRACT_AND_RUN=1 "$asset" --version)" = "hexu-ui $UI_VERSION"
    ;;
  flatpak)
    flatpak-builder --force-clean --disable-rofiles-fuse --default-branch=stable \
      --repo=builds/repo builds/app linux/ai.hexu.app.yml
    flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
      builds/repo "$asset" ai.hexu.app stable
    flatpak install --user -y --noninteractive "$asset"
    test "$(flatpak run ai.hexu.app --version)" = "hexu-ui $UI_VERSION"
    ;;
  *) exit 2 ;;
esac
