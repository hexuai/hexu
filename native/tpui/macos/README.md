# TPUI for macOS

Run `./macos/build.sh` from `native/tpui` with Xcode and Rust 1.98 or newer.
The script builds the Rust desktop entry point as a static library, links the Swift AppKit shell and signs `target/bench-fast/TPUI.app` ad hoc for local use.
The app uses the existing TPUI config, session and daemon settings.

`make tpui-dmg` in the root of the repository writes a disk image for Apple silicon and Intel to
`dist/`, with an optimized build for macOS 13 or newer. It needs both Rust targets
(`rustup target add aarch64-apple-darwin x86_64-apple-darwin`) and Zig 0.17 or newer. The app is not
notarized, so macOS blocks the first start of a downloaded one. Allow it in **System Settings → Privacy
& Security → Open Anyway**.

A released app updates itself, for which it has to be in a folder that you can write to, such as
**Applications**. If macOS refuses the change, allow TPUI in **System Settings → Privacy & Security →
App Management**. Without a developer certificate, macOS takes each version for another app and asks
again for access, for example to the microphone.

Run the desktop UI suite with `cargo test --locked --profile bench-fast --bin tpui ui::`. To test menus with an isolated profile, start the mobile fixture and run from `native/tpui`.

```sh
profile=$(mktemp -d)
XDG_CONFIG_HOME="$profile/config" XDG_STATE_HOME="$profile/state" \
  target/bench-fast/TPUI.app/Contents/MacOS/TPUI --url ws://127.0.0.1:17677/ws
```

Use **View** to toggle both side panels, open and close the command palette
and file finder, and focus the composer. Both **File** actions should open
agent creation without submitting a prompt.
