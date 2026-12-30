# TPUI for macOS

From `native/tpui` (Xcode, Rust 1.98+), run `./macos/build.sh` to build the Rust static library, link the Swift AppKit shell, and ad-hoc sign `target/bench-fast/TurboPaseo.app` (shares existing TPUI config, session, and daemon settings). Bundle ID (`sh.paseo.tpui.macos`) and executable (`Contents/MacOS/TPUI`) stay unchanged to keep permissions, preferences, and upgrades from `TPUI.app`.

Repo root: `make tpui-dmg` builds universal DMG (macOS 13+, Apple silicon + Intel) in `dist/` (needs `rustup target add aarch64-apple-darwin x86_64-apple-darwin`, Zig 0.17+). Unsigned downloads need **System Settings → Privacy & Security → Open Anyway** on first launch. Self-update works in writable folders (e.g., **Applications**; allow **Privacy & Security → App Management** if blocked). Without a developer cert, updates re-prompt permissions (e.g., mic).

UI tests: `cargo test --locked --profile bench-fast --bin tpui ui::`. Isolated menu test (with mobile fixture running, from `native/tpui`):

```sh
profile=$(mktemp -d)
XDG_CONFIG_HOME="$profile/config" XDG_STATE_HOME="$profile/state" \
  target/bench-fast/TurboPaseo.app/Contents/MacOS/TPUI --url ws://127.0.0.1:17677/ws
```

Check **View** toggles both side panels, palette, file finder, and composer focus; both **File** actions open agent creation without submitting.
