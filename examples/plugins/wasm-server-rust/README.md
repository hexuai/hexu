# Rust server tally

Use stable Rust with `rustup target add wasm32-unknown-unknown`. The crate uses `no_std` and has no dependencies.

From this directory, run `./build.sh`. Install the folder containing `paseo-plugin.json` and `server.wasm` on a [WASM-enabled test daemon](../../../docs/research/wasm-server-plugin-poc.md#run-an-example). No compiler is needed at runtime.

In an interactive session, call `rust_tally_add` with `{"by":3}`, then `rust_tally_read` with `{}`. Both return the count and the host time in milliseconds. The tally starts at zero and persists across reloads. All sessions using this installation share it.

[Guest source](src/lib.rs) · [Server ABI and limits](../../../docs/research/wasm-server-plugin-poc.md#server-abi-v1)
