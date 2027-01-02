# Tally (Rust)

Dependency-free `no_std` Rust WebAssembly server plugin that exposes a persistent shared tally via WASM Server ABI v1 host KV, logging, and clock imports.

| Field | Value |
| --- | --- |
| **Plugin ID** | `wasm-server-rust` |
| **Adapter pattern** | WASM Server ABI v1 (`wasm.abi: 1`, `wasm.server: "server.wasm"`) |
| **Supported hosts** | **Hexu** experimental WASM server host (WASM-enabled daemon); not supported by upstream Paseo |
| **Manifest** | [paseo-plugin.json](paseo-plugin.json) (`requirements.paseo: ">=0.22.4"`, `wasm.abi: 1`) |
| **State** | Persistent shared tally stored in host KV (`tally` key); survives server reloads across all sessions |

## Entry points & metadata

Declaring `"wasm": { "abi": 1, "server": "server.wasm" }` selects the WASM ABI v1 server host exclusively (no script client or server fallthrough).

- [paseo-plugin.json](paseo-plugin.json): Declares `id: "wasm-server-rust"`, `requirements.paseo: ">=0.22.4"`, and `"wasm": { "abi": 1, "server": "server.wasm" }` (no `managerActions`; tools are discovered at runtime via `hexu.manifest`).
- [src/lib.rs](src/lib.rs): `no_std` Rust guest exporting `hexu_input_v1`, `hexu_eval_v1`, and `hexu_server_shutdown`, calling `hexu_host_kv_get`, `hexu_host_kv_set`, `hexu_host_log`, and `hexu_host_now_ms`.
- [Cargo.toml](Cargo.toml) & [build.sh](build.sh): Builds `server.wasm` for `wasm32-unknown-unknown` with `-zstack-size=32768` and `--max-memory=131072`.

### Discovered RPCs & tools (`hexu.manifest`)

| Method | Tool name | Input | Purpose |
| --- | --- | --- | --- |
| `tally.add` | `rust_tally_add` | `{ by: integer (1..1000000) }` (`additionalProperties: false`) | Increment the persisted tally and return `{ count, nowMs }` |
| `tally.read` | `rust_tally_read` | `{}` (`additionalProperties: false`) | Read the persisted tally and return `{ count, nowMs }` |

## Build and try locally

Requires stable Rust with the `wasm32-unknown-unknown` target. No compiler is needed at runtime.

1. Build `server.wasm` from this directory (`examples/plugins/wasm-server-rust/`):

```sh
rustup target add wasm32-unknown-unknown
./build.sh
hexu plugin discover "$PWD" --json
```

2. Install the folder containing `paseo-plugin.json` and `server.wasm` on a [WASM-enabled test daemon](../../../docs/research/wasm-server-plugin-poc.md#run-an-example), or link it from the `hexu` checkout root:

```sh
hexu plugin add "$PWD/examples/plugins/wasm-server-rust" --link --enable
```

3. In an interactive session, call `rust_tally_add` with `{"by":3}`, then `rust_tally_read` with `{}`. Both return the count and host timestamp in milliseconds.

## Related docs

- [Plugin examples](../README.md)
- [Write and ship a plugin](../../../docs/guides/writing-plugins.md)
- [WASM Server ABI v1 and limits](../../../docs/research/wasm-server-plugin-poc.md#server-abi-v1)
- Compare with [Tally (C)](../wasm-server-c/README.md)
