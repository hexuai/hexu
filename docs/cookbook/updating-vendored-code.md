# Updating vendored code and submodules

Sync submodules, pinned crates, generated vendored trees, and Porffor without breaking `--locked` builds or losing local patches.

## Submodules (`paseo` and bundled plugins)

Tracked in [.gitmodules](../../.gitmodules) (`paseo`, `plugins/{alias,cleanup,daybreak,subscriptions,yolo}`).

1. Edit and test inside the submodule.
2. Push submodule commits to their remote (`maci0/paseo` for `paseo/`) **before** committing the pointer in TurboPaseo.
3. For `paseo/`, verify: `make paseo-check && make tpui-wire-check`.

## `fastframe-*` (`native/tpui/Cargo.lock`)

Only [native/tpui/Cargo.lock](../../native/tpui/Cargo.lock) pins `fastframe-*` from [native/tpui/Cargo.toml](../../native/tpui/Cargo.toml).

1. Update deliberately in a dedicated commit:

   ```sh
   cargo update --manifest-path native/tpui/Cargo.toml -p fastframe-fonts -p fastframe-text -p fastframe-scroll -p fastframe-icons -p fastframe-ui
   ```

2. Verify: `make tpui-check && make tpui-web-check`.

## Vendored `egui` / `epaint` (`native/tpui/vendor/`)

Overrides crates.io via `[patch.crates-io]` ([vendor/README.md](../../native/tpui/vendor/README.md)).

1. Update versions/checksums in [vendor.ts](../../native/tpui/vendor/vendor.ts) (and `local.patch` if needed).
2. Regenerate and verify: `bun native/tpui/vendor/vendor.ts && bun native/tpui/vendor/vendor.ts --check && make tpui-check`.

## Vendored `xterm.js` (`native/xterm/`)

`native/xterm/upstream/` is generated; **never edit it directly** ([xterm/README.md](../../native/xterm/README.md)).

1. Edit [local.patch](../../native/xterm/local.patch) or pins in [scripts/vendor.ts](../../native/xterm/scripts/vendor.ts).
2. Regenerate and verify: `bun native/xterm/scripts/vendor.ts && bun native/xterm/scripts/vendor.ts --check && make porffor-xterm-check`.

## Porffor (`porffor-revision`, `patches/porffor/`)

1. Bump [porffor-revision](../../porffor-revision) via `make porffor-latest` or update `patches/porffor/` and [porffor-patches.md](../guides/porffor-patches.md).
2. Verify: `make porffor-smoke && make porffor-parity-check`.
