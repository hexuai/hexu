# C11 server tally

Use Clang with the wasm32 backend and `wasm-ld` (on Ubuntu, install `clang` and `lld`). This freestanding C11 module links without libc.

From this directory, run `./build.sh`. Install the folder containing `paseo-plugin.json` and `server.wasm` on a [WASM-enabled test daemon](../../../docs/research/wasm-server-plugin-poc.md#run-an-example). No compiler is needed at runtime.

In an interactive session, call `c_tally_add` with `{"by":3}`, then `c_tally_read` with `{}`. Both return the count and the host time in milliseconds. The tally starts at zero and persists across reloads. All sessions using this installation share it.

[Guest source](tally.c) · [ABI header](hexu_server_wasm.h) · [Server ABI and limits](../../../docs/research/wasm-server-plugin-poc.md#server-abi-v1)
