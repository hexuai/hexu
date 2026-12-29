# TPUI mobile

- **iOS:** UIKit hosts TPUI's Rust/egui UI and daemon client (separate panes for workspaces and conversation); SwiftUI handles connection form and QR scanner.
- **Android:** Views app links this directory's Rust client via JNI, sharing [protocol.rs](../src/protocol.rs) (agent models, timeline decoding, request builders): browses/searches <=200 active agents, loads latest timeline page (100 entries with whole turns), queues messages during active turns, clears composer on daemon acceptance.
- **Pairing:** Run `paseo daemon pair` (requires protected relay), scan QR / pick saved QR image / paste link, then **Connect** (pairing links stay in memory for current launch only).
- **Direct:** Enter `wss://host/ws` (`ws://` on trusted networks only, device-reachable address) + optional daemon password (saved without query parameters).

## Build on Apple silicon

Requires rustup (Rust 1.98+), Xcode + iOS SDK, XcodeGen; Android adds JDK 21, Gradle 9.9.0, SDK platform 37.2, build tools 37.0.0, NDK 28.2.13676358 (`ANDROID_HOME` if not `~/Library/Android/sdk`, `ANDROID_NDK_HOME`, `GRADLE` if outside PATH). From this directory:

```sh
rustup target add aarch64-apple-ios-sim aarch64-apple-ios aarch64-linux-android
export PATH="$(dirname "$(rustup which rustc)"):$PATH"
./build.sh simulator   # ./build.sh device | ./build.sh android
```

Outputs: unsigned `ios/build/Build/Products/Release-{iphonesimulator,iphoneos}/TPUI.app`, `android/build/outputs/apk/debug/TPUI-debug.apk`. For device runs, open generated `ios/TPUI.xcodeproj` to set signing team and unique bundle ID (regenerating overwrites manual Xcode settings).

## Verify & TestFlight

- Rust unit tests: `cargo test --locked`. Live daemon check (needs >=1 active agent): `TPUI_TEST_URL=<ws-or-pairing-url> cargo test read_only_daemon -- --ignored`.
- Fixture (`cargo run --locked --example fixture` in another terminal): run TPUI scheme tests in Xcode (ARM64 simulator); on Android emulator, `adb reverse tcp:17677 tcp:17677`, connect to `ws://127.0.0.1:17677/ws`, open **Mobile test**, send **Hello**, verify under **You**.
- Automated Android smoke (fixture running, APK installed): `ANDROID_SERIAL=emulator-5554 node android/smoke.mjs` (`adb devices` serial; restarts TPUI, uses port 17677).
- **TestFlight:** Sign in to Xcode with an Apple Developer team authorized for `sh.paseo.tpui`, set `DEVELOPMENT_TEAM=<team-id>`, run `./ios/testflight.sh`.
