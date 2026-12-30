# Maintainer: TurboPaseo contributors
pkgbase=turbopaseo
pkgname=('turbopaseo' 'tpui')
pkgver=0.23.0
pkgrel=7
arch=('x86_64' 'aarch64')
url='https://github.com/maci0/turbopaseo'
license=('Apache-2.0' 'MIT' 'OFL-1.1')
makedepends=('git' 'nodejs>=24' 'npm' 'rust' 'cargo' 'pkgconf' 'clang' 'python' 'zig>=0.17' 'cmake' 'zstd')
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
  depends=('git')
  optdepends=(
    'tpui: native fastframe/egui desktop UI (alternative UI)'
    'openssh: SSH connections and Git remotes'
  )

  local _arch_name="linux-x64"
  if [[ "$CARCH" == "aarch64" ]]; then
    _arch_name="linux-arm64"
  fi

  install -dm755 "${pkgdir}/usr/lib" "${pkgdir}/usr/bin"
  "${_root}/dist/paseo-tp-${_arch_name}" --unpack="${pkgdir}/usr/lib/turbopaseo"
  ln -s ../lib/turbopaseo/paseo-tp "${pkgdir}/usr/bin/paseo-tp"
  ln -s paseo-tp "${pkgdir}/usr/bin/paseo"
  install -Dm755 "${_root}/dist/tp-${_arch_name}" "${pkgdir}/usr/bin/tp"
}

package_tpui() {
  pkgdesc='TurboPaseo native desktop UI for the Paseo daemon (fastframe + egui)'
  depends=('glibc' 'gcc-libs' 'libglvnd' 'wayland' 'libxkbcommon' 'libxcb' 'fontconfig' 'desktop-file-utils')
  optdepends=('turbopaseo: native local Paseo daemon')

  local _bin="${_root}/builds/tpui/tpui"
  install -Dm755 "${_bin}" "${pkgdir}/usr/bin/tpui"
  install -Dm644 "${_root}/builds/tpui/tpui-licenses.txt" -t "${pkgdir}/usr/share/licenses/tpui"
  install -Dm644 "${_root}/native/tpui/assets/turbopaseo.desktop" \
    "${pkgdir}/usr/share/applications/turbopaseo.desktop"
  for _sz in 16x16 32x32 48x48 64x64 128x128 256x256 512x512; do
    install -Dm644 "${_root}/native/tpui/assets/icons/${_sz}/tpui.png" \
      "${pkgdir}/usr/share/icons/hicolor/${_sz}/apps/tpui.png"
  done
}
