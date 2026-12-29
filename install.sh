#!/bin/sh
set -eu

REPO="${TURBOPASEO_REPO:-maci0/turbopaseo}"
PREFIX="${TP_PREFIX:-$HOME/.local}"
BIN_DIR="$PREFIX/bin"

os="$(uname -s)"
arch="$(uname -m)"

case "$os/$arch" in
  Linux/x86_64|Linux/amd64)
    host="linux-x64"
    ;;
  Darwin/arm64)
    host="darwin-arm64"
    ;;
  Darwin/x86_64)
    host="darwin-x64"
    ;;
  *)
    printf 'Unsupported platform: %s/%s (releases are for Linux x86_64, macOS and Windows x64)\n' "$os" "$arch" >&2
    exit 1
    ;;
esac

if ! command -v curl >/dev/null 2>&1; then
  printf 'curl is required to install turbopaseo\n' >&2
  exit 1
fi

if command -v sha256sum >/dev/null 2>&1; then
  sha256_check() { sha256sum -c "$1"; }
elif command -v shasum >/dev/null 2>&1; then
  sha256_check() { shasum -a 256 -c "$1"; }
else
  printf 'sha256sum or shasum is required to verify the download\n' >&2
  exit 1
fi

base_url="https://github.com/$REPO/releases/latest/download"
asset="tp-$host"

tmp_dir="$(mktemp -d)"
new_tp="$BIN_DIR/.tp.$$"
trap 'rm -rf "$tmp_dir" "$new_tp"' EXIT INT TERM

printf 'Downloading %s...\n' "$asset"
curl -fsSL "$base_url/$asset" -o "$tmp_dir/$asset"
curl -fsSL "$base_url/$asset.sha256" -o "$tmp_dir/$asset.sha256"

(
  cd "$tmp_dir"
  sha256_check "$asset.sha256"
)

mkdir -p "$BIN_DIR"
install -m 755 "$tmp_dir/$asset" "$new_tp"
mv -f "$new_tp" "$BIN_DIR/tp"

TP_PREFIX="$PREFIX" "$BIN_DIR/tp" install

case ":${PATH:-}:" in
  *":$BIN_DIR:"*) ;;
  *)
    printf '\nAdd %s to your PATH:\n  export PATH="%s:$PATH"\n' "$BIN_DIR" "$BIN_DIR"
    ;;
esac
