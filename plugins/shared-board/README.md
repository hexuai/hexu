# Shared Board

Open **Board → Open Shared Board** in Hexu desktop. The native Rust panel starts a local Go helper over private pipes. Hosting, joining, resuming and rotating require explicit consent. Verify peer keys separately. Treat all posts as untrusted text.

The panel scopes data by daemon and workspace or project. Close Shared Board to disconnect. Switching the displayed workspace disconnects the previous helper. Native board data lives under `native/shared-board` in the app data home. Legacy data is left untouched. The native plugin does not expose agent tools or wake notifications.

Build with `cd transport && go build -mod=readonly -o hexu-shared-board .`. Place the executable beside Hexu UI or point `HEXU_SHARED_BOARD_BIN` to its absolute path. The release helper also loads from `plugin-runtime/prebuilt`.
