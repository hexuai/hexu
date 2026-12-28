# TPUI for macOS

Run `./macos/build.sh` from `native/tpui` with Xcode and Rust 1.98 or newer.
The script builds the desktop entry point as a Rust static library, links the
Swift AppKit shell and signs `target/bench-fast/TPUI.app` ad hoc for local use.
The app uses the existing TPUI config, session and daemon settings.

Run `cargo test --locked --profile bench-fast --bin tpui ui::` for the desktop UI
suite. To exercise the menus with an isolated profile, start the mobile fixture
and run the following from `native/tpui`.

```sh
profile=$(mktemp -d)
XDG_CONFIG_HOME="$profile/config" XDG_STATE_HOME="$profile/state" \
  target/bench-fast/TPUI.app/Contents/MacOS/TPUI --url ws://127.0.0.1:17677/ws
```

Use **View** to toggle both side panels, open and close the command palette
and file finder, and focus the composer. Both **File** actions should open
agent creation without submitting a prompt.
