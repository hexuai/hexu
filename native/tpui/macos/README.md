# TPUI for macOS

From `native/tpui` (Xcode, Rust 1.98+), run `./macos/build.sh` to build the Rust desktop executable with its AppKit handlers and ad-hoc sign `target/bench-fast/TurboPaseo.app` (shares existing TPUI config, session, and daemon settings). Bundle ID (`sh.paseo.tpui.macos`) and executable (`Contents/MacOS/TPUI`) stay unchanged to keep permissions, preferences, and upgrades from `TPUI.app`.

Repo root: `make tpui-dmg` builds universal DMG (macOS 13+, Apple silicon + Intel) in `dist/` (needs `rustup target add aarch64-apple-darwin x86_64-apple-darwin`, Zig 0.17+). Unsigned downloads need **System Settings → Privacy & Security → Open Anyway** on first launch. Self-update works in writable folders (e.g., **Applications**; allow **Privacy & Security → App Management** if blocked). Without a developer cert, updates re-prompt permissions (e.g., mic).

UI tests: `cargo test --locked --profile bench-fast --bin tpui ui::`. Isolated menu test (with mobile fixture running, from `native/tpui`):

```sh
profile=$(mktemp -d)
XDG_CONFIG_HOME="$profile/config" XDG_STATE_HOME="$profile/state" \
  target/bench-fast/TurboPaseo.app/Contents/MacOS/TPUI --url ws://127.0.0.1:17677/ws
```

Check **View** toggles both side panels, palette, file finder, and composer focus; both **File** actions open agent creation without submitting.

## SDK-free Linux builds

On Linux, install Zig 0.17.1, LLVM with `llvm-ar` and `llvm-objcopy`, CMake, Python 3, and the Rust targets `aarch64-apple-darwin` and `x86_64-apple-darwin`. From the repo root, run `bash native/tpui/macos/cross-build.sh tpui aarch64-apple-darwin`. Pass `tp` for the CLI or `x86_64-apple-darwin` for Intel.

The script uses Zig's Darwin headers and generates linker stubs from the locked Cargo dependencies. Pass `check` as the third argument to type-check TPUI's tests. The release workflow builds both architectures on Sortie and combines them into an ad-hoc-signed app in the universal `tpui-macos.dmg`. Linux and Windows publishing can proceed independently of macOS.

Run [TPUI macOS check](../../../.github/workflows/tpui-check-macos.yml) with `sdk_free_product` set to `tp` or `tpui` to launch a release-profile candidate on Apple silicon and Intel.
