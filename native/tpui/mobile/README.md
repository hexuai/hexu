# TPUI mobile

On iPhone, the UIKit host runs TPUI's Rust/egui interface and daemon client.
The workspace list and conversation occupy separate panes. SwiftUI supplies the
connection form and QR scanner.

The Android Views app links the Rust client in this directory through JNI. It
shares [TPUI's protocol module](../src/protocol.rs) for agent models, timeline
decoding and request builders.

Run `paseo daemon pair` on a daemon with relay enabled. In TPUI, select **Scan QR code**
or paste the pairing link into the daemon field, then select **Connect**. Pairing requires
a daemon that supports protected relay sessions. If the camera is unavailable, paste the
link instead. The apps keep pairing links in memory for the current launch.

For a direct connection, enter `wss://host/ws` and supply any daemon password separately.
The apps remember direct endpoints without query parameters. Use unencrypted `ws://` only
on a trusted network and use an address the device can reach.

On Android, browse or search the active directory (up to 200 agents), read the latest timeline
page (100 entries requested with whole turns), and send text. During an active turn,
messages queue. The composer clears when the daemon accepts the message.

## Build on Apple silicon

Use Rust 1.98 or newer through rustup, Xcode with an iOS SDK, and XcodeGen.
Android requires JDK 21, Gradle 9.9.0, SDK platform 37.2, build tools 37.0.0
and NDK 28.2.13676358. Set `ANDROID_HOME` if the SDK is outside
`~/Library/Android/sdk`, `ANDROID_NDK_HOME` for another NDK path and
`GRADLE` for a Gradle executable outside PATH.

Run from this directory.

```sh
rustup target add aarch64-apple-ios-sim aarch64-apple-ios aarch64-linux-android
export PATH="$(dirname "$(rustup which rustc)"):$PATH"
./build.sh simulator
./build.sh device
./build.sh android
```

The unsigned apps are in `ios/build/Build/Products/Release-{iphonesimulator,iphoneos}/TPUI.app`.
For an iPhone, open the generated `ios/TPUI.xcodeproj`, select your signing team and a
unique bundle ID, then run on the device. Regenerating the project replaces manual
Xcode settings. The Android debug APK is in `android/build/outputs/apk/debug/TPUI-debug.apk`.

## Verify

Run `cargo test --locked`. To read a live directory and one timeline, set
`TPUI_TEST_URL` to a WebSocket URL or pairing link for a daemon with at least one active agent and run
`cargo test read_only_daemon -- --ignored`.

After building, run `cargo run --locked --example fixture` in another terminal.
Run the TPUI scheme's tests in Xcode on an ARM64 simulator. On an Android emulator,
run `adb reverse tcp:17677 tcp:17677` and connect to `ws://127.0.0.1:17677/ws`.
Open **Mobile test**, send **Hello**, and verify that the message appears under **You**.

For the automated Android checks, install the APK on a test emulator and run
`ANDROID_SERIAL=emulator-5554 node android/smoke.mjs` with the fixture running.
Use the serial from `adb devices`. The test restarts TPUI and uses emulator port 17677.

## TestFlight

Sign in to Xcode with an Apple Developer team that can upload builds for the
App Store Connect record matching `sh.paseo.tpui`. Set `DEVELOPMENT_TEAM` to
its team ID and run `./ios/testflight.sh` to archive and upload the iPhone app.
