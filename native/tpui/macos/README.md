# TPUI for macOS

From `native/tpui` (Xcode, Rust 1.98+), run `./macos/build.sh` to build the Rust desktop entry as a static library, link the Swift AppKit shell, and ad-hoc sign `target/bench-fast/TurboPaseo.app` (shares existing TPUI config, session, and daemon settings). The bundle identifier (`sh.paseo.tpui.macos`) and internal executable (`Contents/MacOS/TPUI`) stay unchanged to preserve macOS permissions, preferences, and upgrades from `TPUI.app`.

From repo root, `make tpui-dmg` builds a universal (Apple silicon + Intel, macOS 13+) DMG in `dist/` (requires `rustup target add aarch64-apple-darwin x86_64-apple-darwin` and Zig 0.17+). Unsigned downloads require **System Settings → Privacy & Security → Open Anyway** on first launch. Released apps self-update when placed in a writable folder (e.g., **Applications**; allow in **Privacy & Security → App Management** if blocked). Without a developer certificate, macOS treats each update as a new app and re-prompts for permissions (e.g., microphone).

Run UI tests: `cargo test --locked --profile bench-fast --bin tpui ui::`. To test menus with an isolated profile, start the mobile fixture and run from `native/tpui`:

```sh
profile=$(mktemp -d)
XDG_CONFIG_HOME="$profile/config" XDG_STATE_HOME="$profile/state" \
  target/bench-fast/TurboPaseo.app/Contents/MacOS/TPUI --url ws://127.0.0.1:17677/ws
```

Verify **View** toggles both side panels, opens/closes command palette and file finder, and focuses the composer; both **File** actions open agent creation without submitting.
