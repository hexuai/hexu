# Maintainer: Turbopaseo contributors
pkgbase=turbopaseo
pkgname=('turbopaseo' 'tpui')
pkgver=0.23.0
pkgrel=2
arch=('x86_64' 'aarch64')
url='https://github.com/maci0/turbopaseo'
license=('Apache-2.0' 'MIT' 'OFL-1.1')
makedepends=('git' 'nodejs>=24' 'npm' 'rust' 'cargo' 'pkgconf' 'clang' 'python' 'zig>=0.17')
options=('!strip' '!debug' '!lto')

_root="${startdir}"

build() {
  cd "${_root}"
  make dist

  export CARGO_TARGET_DIR="${srcdir}/tpui-target"
  make -C "${_root}" tpui TPUI_TARGET="${CARGO_TARGET_DIR}"
}

check() {
  export CARGO_TARGET_DIR="${srcdir}/tpui-target"
  make -C "${_root}" tpui-check TPUI_TARGET="${CARGO_TARGET_DIR}"
}

package_turbopaseo() {
  pkgdesc='Native Porffor-compiled Paseo CLI, daemon supervisor, and worker'
  depends=('glibc' 'gcc-libs' 'openssl' 'zlib' 'sqlite' 'git')
  optdepends=(
    'tpui: native fastframe/egui desktop UI (alternative UI)'
    'openssh: SSH connections and Git remotes'
  )

  local _arch_name="linux-x64"
  if [[ "$CARCH" == "aarch64" ]]; then
    _arch_name="linux-arm64"
  fi

  local _tarball
  _tarball="$(find "${_root}/dist" -maxdepth 1 -name "paseo-*-porffor-${_arch_name}.tar.gz" | sort | tail -n 1)"
  if [[ -z "$_tarball" ]]; then
    error "Porffor distribution tarball not found in ${_root}/dist"
    return 1
  fi

  local _stage="${srcdir}/turbopaseo-stage"
  rm -rf "${_stage}"
  mkdir -p "${_stage}"
  tar -xzf "${_tarball}" -C "${_stage}"

  local _bundle
  _bundle="$(find "${_stage}" -mindepth 1 -maxdepth 1 -type d | head -n 1)"

  install -dm755 "${pkgdir}/usr/lib/turbopaseo" "${pkgdir}/usr/bin"
  cp -a "${_bundle}/." "${pkgdir}/usr/lib/turbopaseo/"
  ln -s ../lib/turbopaseo/paseo "${pkgdir}/usr/bin/paseo"

  if [[ -f "${_root}/dist/tp-${_arch_name}" ]]; then
    install -Dm755 "${_root}/dist/tp-${_arch_name}" "${pkgdir}/usr/bin/tp"
  fi
}

package_tpui() {
  pkgdesc='Ultra-fast native desktop UI for the Paseo daemon (fastframe + egui)'
  depends=('glibc' 'gcc-libs' 'libglvnd' 'wayland' 'libxkbcommon' 'libxcb' 'fontconfig')
  optdepends=('turbopaseo: native local Paseo daemon')

  local _bin="${srcdir}/tpui-target/release/tpui"
  install -Dm755 "${_bin}" "${pkgdir}/usr/bin/tpui"
  install -Dm644 "${_root}/native/ghostty/LICENSE" "${pkgdir}/usr/share/licenses/tpui/libghostty-vt"
  install -Dm644 "${_root}/native/tpui/assets/fonts/JetBrainsMono-OFL.txt" \
    "${pkgdir}/usr/share/licenses/tpui/JetBrainsMono"
  install -Dm644 "${_root}/native/tpui/assets/tpui.desktop" \
    "${pkgdir}/usr/share/applications/tpui.desktop"
  for _sz in 16x16 32x32 48x48 64x64 128x128 256x256 512x512; do
    install -Dm644 "${_root}/native/tpui/assets/icons/${_sz}/tpui.png" \
      "${pkgdir}/usr/share/icons/hicolor/${_sz}/apps/tpui.png"
  done
}
