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

releases="${TP_GITHUB:-https://github.com}/$REPO/releases"

tmp_dir="$(mktemp -d)"
new_tp="$BIN_DIR/.tp.$$"
new_app=""
old_app=""
app_target=""
disk=""
cleanup() {
  if [ -n "$disk" ]; then hdiutil detach -quiet -force "$disk" </dev/null || true; fi
  if [ -n "$old_app" ] && [ -n "$app_target" ] && [ -d "$old_app" ] && [ ! -e "$app_target" ]; then
    mv "$old_app" "$app_target" || true
  fi
  rm -rf "$tmp_dir" "$new_tp"
  if [ -n "$new_app" ]; then rm -rf "$new_app"; fi
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# Whether release $1 has file $2. Ends the script if GitHub gives no clear answer.
has_file() {
  code="$(curl -sSL -o /dev/null -w '%{http_code}' "$releases/download/$1/$2.sha256")" || exit 1
  case "$code" in
    200) return 0 ;;
    404) return 1 ;;
  esac
  printf '%s/download/%s/%s.sha256: HTTP %s\n' "$releases" "$1" "$2" "$code" >&2
  exit 1
}

# Prints the latest release that has file $1, or nothing. The macOS files are added to a release
# later than the others, or never, so an older release can be the latest one with them.
release_with() {
  if has_file "$latest" "$1"; then
    printf '%s\n' "$latest"
    return
  fi
  if [ "$os" != Darwin ]; then return; fi
  curl -fsSL "$releases.atom" -o "$tmp_dir/releases.atom" || exit 1
  seen=""
  for tag in $(sed -n 's|.*href="[^"]*/releases/tag/\([A-Za-z0-9._-]*\)".*|\1|p' "$tmp_dir/releases.atom"); do
    if [ "$tag" = "$latest" ]; then seen=1; continue; fi
    if [ -n "$seen" ] && has_file "$tag" "$1"; then
      printf '%s\n' "$tag"
      return
    fi
  done
}

# Downloads file $2 of release $1 into $tmp_dir and checks its sum.
fetch() {
  printf 'Downloading %s from %s...\n' "$2" "$1"
  curl -fsSL "$releases/download/$1/$2" -o "$tmp_dir/$2" &&
    curl -fsSL "$releases/download/$1/$2.sha256" -o "$tmp_dir/$2.sha256" &&
    (cd "$tmp_dir" && sha256_check "$2.sha256")
}

# Installs TurboPaseo.app into /Applications (or ~/Applications if not writable),
# migrating any existing TPUI.app install.
install_app() {
  image=tpui-macos.dmg
  app_tag="$(release_with "$image")" || return 1
  if [ -z "$app_tag" ]; then
    printf 'No release has TPUI for macOS yet. Run this script again later.\n' >&2
    return 1
  fi
  fetch "$app_tag" "$image" || return 1

  system_apps="${TP_SYSTEM_APPLICATIONS:-/Applications}"
  if [ -d "$HOME/Applications/TurboPaseo.app" ]; then
    folder="$HOME/Applications"
  elif [ -d "$system_apps/TurboPaseo.app" ]; then
    folder="$system_apps"
  elif [ -d "$HOME/Applications/TPUI.app" ]; then
    folder="$HOME/Applications"
  elif [ -d "$system_apps/TPUI.app" ]; then
    folder="$system_apps"
  elif [ -d "$system_apps" ] && [ -w "$system_apps" ]; then
    folder="$system_apps"
  else
    folder="$HOME/Applications"
  fi
  app="$folder/TurboPaseo.app"
  app_target="$app"
  legacy_app="$folder/TPUI.app"
  mkdir -p "$folder" "$tmp_dir/disk" || return 1
  if [ ! -e "$app" ]; then
    for leftover in "$folder"/.TurboPaseo.app.old.*; do
      if [ -d "$leftover" ]; then
        mv "$leftover" "$app" || true
        break
      fi
    done
  fi
  new_app="$folder/.TurboPaseo.app.$$"
  disk="$tmp_dir/disk"
  if ! hdiutil attach -quiet -nobrowse -readonly -noautoopen -mountpoint "$disk" "$tmp_dir/$image" </dev/null; then
    disk=""
    return 1
  fi
  if [ -d "$disk/TurboPaseo.app" ]; then
    src_app="$disk/TurboPaseo.app"
  elif [ -d "$disk/TPUI.app" ]; then
    src_app="$disk/TPUI.app"
  else
    printf 'Disk image %s does not contain TurboPaseo.app or TPUI.app\n' "$image" >&2
    return 1
  fi
  ditto "$src_app" "$new_app" || return 1
  hdiutil detach -quiet -force "$disk" </dev/null || true
  disk=""
  if ! "$new_app/Contents/MacOS/TPUI" --version </dev/null >/dev/null; then
    printf 'TurboPaseo does not start on this Mac. It needs macOS 13 or newer.\n' >&2
    return 1
  fi
  old_app=""
  if [ -d "$app" ]; then
    old_app="$folder/.TurboPaseo.app.old.$$"
    mv "$app" "$old_app" || return 1
  fi
  if ! mv "$new_app" "$app"; then
    if [ -n "$old_app" ] && [ -d "$old_app" ]; then mv "$old_app" "$app" || true; fi
    return 1
  fi
  new_app=""
  if [ -n "$old_app" ]; then
    rm -rf "$old_app" || true
    old_app=""
  fi
  app_target=""
  if [ -d "$legacy_app" ]; then
    rm -rf "$legacy_app" || true
  fi

  # Tells tp which release the app is from.
  record="$PREFIX/opt/turbopaseo/tpui-macos.json"
  record_tmp="$record.$$.tmp"
  path="$(printf '%s' "$app" | sed 's/[\\"]/\\&/g')"
  read -r sum _ <"$tmp_dir/$image.sha256"
  mkdir -p "${record%/*}" &&
    printf '{"tag":"%s","sha256":"%s","path":"%s"}\n' "$app_tag" "$sum" "$path" >"$record_tmp" &&
    mv "$record_tmp" "$record" || { rm -f "$record_tmp"; return 1; }
  printf 'Installed TurboPaseo %s in %s\n' "$app_tag" "$app"
}

latest="$(curl -fsS -o /dev/null -w '%{redirect_url}' "$releases/latest")"
latest="${latest##*/releases/tag/}"
case "$latest" in
  '' | */*)
    printf 'No release found at %s/latest\n' "$releases" >&2
    exit 1
    ;;
esac

asset="tp-$host"
tp_tag="$(release_with "$asset")"
if [ -z "$tp_tag" ]; then
  printf 'No release has %s yet\n' "$asset" >&2
  exit 1
fi
fetch "$tp_tag" "$asset"

mkdir -p "$BIN_DIR"
install -m 755 "$tmp_dir/$asset" "$new_tp"
mv -f "$new_tp" "$BIN_DIR/tp"

app_missing=""
if [ "$os" = Darwin ] && ! install_app; then app_missing=1; fi

if [ "$tp_tag" = "$latest" ]; then
  TP_PREFIX="$PREFIX" "$BIN_DIR/tp" install </dev/null
else
  # tp itself takes only the latest release or a file.
  fetch "$tp_tag" "paseo-$asset"
  TP_PREFIX="$PREFIX" "$BIN_DIR/tp" install "$tmp_dir/paseo-$asset" </dev/null
fi

case ":${PATH:-}:" in
  *":$BIN_DIR:"*) ;;
  *)
    printf '\nAdd %s to your PATH:\n  export PATH="%s:$PATH"\n' "$BIN_DIR" "$BIN_DIR"
    ;;
esac

if [ -n "$app_missing" ]; then
  printf '\ntp and the daemon are installed, but TPUI is not\n' >&2
  exit 1
fi
