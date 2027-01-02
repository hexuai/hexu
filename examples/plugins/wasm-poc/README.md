# Wasm Counter (Dual UI + Server)

Single import-free Rust WebAssembly module (`wasm_counter.wasm`) serving both a persistent UI screen (`wasm.ui`) and a stateless addition tool/RPC (`wasm.server`) under WASM ABI v1.

| Field | Value |
| --- | --- |
| **Plugin ID** | `wasm-counter` |
| **Adapter pattern** | WASM UI ABI v1 + WASM Server ABI v1 (`wasm.abi: 1`, `wasm.ui` + `wasm.server`) |
| **Supported hosts** | **Hexu** experimental WASM hosts (`hexu-ui --features wasm-plugins` preview + Node harness [server.ts](server.ts)); not supported by upstream Paseo |
| **Manifest** | [paseo-plugin.json](paseo-plugin.json) (`requirements.paseo: ">=0.22.4"`, `wasm.abi: 1`) |
| **State** | UI preview keeps an in-memory `u32` counter per instance; Node tool harness spawns a fresh stateless subprocess per call (2-second deadline) |

## Entry points & metadata

Declaring `"wasm": { "abi": 1, ... }` selects the WASM ABI v1 host exclusively and never falls through to script entries.

- [paseo-plugin.json](paseo-plugin.json): Points both `wasm.ui` and `wasm.server` at `wasm_counter.wasm` and declares `managerActions["counter.add"]` (`rpc: true`, `effect: "read"`).
- [src/lib.rs](src/lib.rs): Core Wasm guest exporting `hexu_input_v1` and `hexu_eval_v1`. Handles UI screen events (`increment`), `hexu.manifest` discovery (embedding the `counter.add` input schema from `paseo-plugin.json` at compile time), and `counter.add`.
- [build.sh](build.sh): Builds `wasm_counter.wasm` for `wasm32-unknown-unknown` with `--max-memory=4194304`.
- [server.ts](server.ts), [invoke.ts](invoke.ts), [host.ts](host.ts), [counter.test.ts](counter.test.ts): Standalone Node server harness and tests.
- [native/index.hexu.tsx](native/index.hexu.tsx): Native `hexu/plugin` UI baseline used for build/size comparison.

### WASM roles & Manager actions (`paseo-plugin.json`)

| Role / Action | Value / Effect | Details |
| --- | --- | --- |
| `wasm.ui` | `wasm_counter.wasm` | Persistent counter screen (`id: "counter"`) with **Add one** button |
| `wasm.server` | `wasm_counter.wasm` | Responds to `hexu.manifest` (tool `counter_add`) and `counter.add` |
| `counter.add` (`managerActions`) | `rpc: true`, `effect: "read"` | `{ count, by }` unsigned 32-bit integers (`additionalProperties: false`); adds without mutating state |

## Build and try locally

Requires Rust 1.101+, Node 22.24+, and the sibling `hexu-ui` checkout. Run from this directory (`examples/plugins/wasm-poc/`):

```sh
rustup target add wasm32-unknown-unknown
./build.sh
node server.ts 39 3
cargo run --locked --manifest-path ../../../../hexu-ui/Cargo.toml --features wasm-plugins --bin hexu-ui -- --wasm-plugin "$PWD"
```

- `node server.ts 39 3` prints `{"count":42}`.
- Click **Add one** in the `hexu-ui` preview to increment from `0` to `1`.
- Inspect `hexu.manifest` discovery (rebuild via `./build.sh` after editing the schema in `paseo-plugin.json`):

```sh
node --input-type=module -e 'import { handle } from "./server.ts"; console.log(JSON.stringify(await handle("hexu.manifest")))'
```

- Validate manifest discovery without running plugin code: `hexu plugin discover "$PWD" --json`.

This is a standalone preview and does not install the plugin or register tools with a running daemon.

## Related docs

- [Plugin examples](../README.md)
- [Write and ship a plugin](../../../docs/guides/writing-plugins.md)
- [Portable WASM UI research report](../../../docs/research/wasm-plugin-poc.md)
- [WASM server plugins research report](../../../docs/research/wasm-server-plugin-poc.md)
