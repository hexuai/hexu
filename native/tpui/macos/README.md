# TPUI for macOS

In `native/tpui` (Xcode, Rust 1.98+), `./macos/build.sh` builds Rust desktop binary+AppKit handlers and ad-hoc signs `target/bench-fast/TurboPaseo.app` (shares config/session/daemon settings). Bundle ID `sh.paseo.tpui.macos` and `Contents/MacOS/TPUI` stay fixed to keep permissions/preferences/upgrades from `TPUI.app`.

Repo root: `make tpui-dmg` builds universal DMG (macOS 13+, Apple silicon+Intel) in `dist/` (needs `rustup target add aarch64-apple-darwin x86_64-apple-darwin`, Zig 0.17+). Unsigned downloads need **System Settings → Privacy & Security → Open Anyway** once. Self-update needs writable dir (e.g. **Applications**; allow **Privacy & Security → App Management** if blocked); without developer cert, updates re-prompt permissions (e.g. mic).

UI tests: `cargo test --locked --profile bench-fast --bin tpui ui::`. Isolated menu check (mobile fixture running, `native/tpui`):
```sh
profile=$(mktemp -d)
XDG_CONFIG_HOME="$profile/config" XDG_STATE_HOME="$profile/state" \
  target/bench-fast/TurboPaseo.app/Contents/MacOS/TPUI --url ws://127.0.0.1:17677/ws
```
Verify **View** toggles both side panels/palette/file finder/composer focus; both **File** actions open agent creation without submitting.

## SDK-free Linux builds

Needs Zig 0.17.1, LLVM (`llvm-ar`/`llvm-objcopy`), CMake, Python 3, Rust targets `aarch64-apple-darwin`+`x86_64-apple-darwin`. Repo root: `bash native/tpui/macos/cross-build.sh tpui aarch64-apple-darwin` (`tp` CLI; `x86_64-apple-darwin` Intel; 3rd arg `check` type-checks TPUI tests). Uses Zig Darwin headers and generates linker stubs from locked Cargo deps. Release builds both arches on Sortie into ad-hoc-signed universal `tpui-macos.dmg`; Linux/Windows publish independently. Run [TPUI macOS check](../../../.github/workflows/tpui-check-macos.yml) (`sdk_free_product`=`tp`|`tpui`) to test release builds on both arches.
