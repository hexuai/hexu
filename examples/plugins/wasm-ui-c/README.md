# Wasm Counter (C)

Freestanding C11 WebAssembly UI plugin (no libc, SDK, or host imports) rendering an interactive counter screen in Hexu's experimental WASM UI ABI v1 preview host.

| Field | Value |
| --- | --- |
| **Plugin ID** | `wasm-ui-c` |
| **Adapter pattern** | WASM UI ABI v1 (`wasm.abi: 1`, `wasm.ui: "ui.wasm"`) |
| **Supported hosts** | **Hexu** experimental WASM UI preview (`hexu-ui --features wasm-plugins`); not supported by upstream Paseo |
| **Manifest** | [paseo-plugin.json](paseo-plugin.json) (`requirements.paseo: ">=0.22.4"`, `wasm.abi: 1`) |
| **State** | In-memory `uint32_t` counter starting at `0` on each preview launch |

## Entry points & metadata

Declaring `"wasm": { "abi": 1, "ui": "ui.wasm" }` selects the WASM ABI v1 UI host exclusively (no server role, no `managerActions`, and no script fallthrough).

- [paseo-plugin.json](paseo-plugin.json): Declares `id: "wasm-ui-c"`, `requirements.paseo: ">=0.22.4"`, and `"wasm": { "abi": 1, "ui": "ui.wasm" }`.
- [counter.c](counter.c): Freestanding C11 guest exporting `hexu_input_v1` and `hexu_eval_v1`. Matches Hexu's compact generation-checked press event byte-for-byte to avoid needing a JSON parser.
- [hexu_plugin_wasm.h](hexu_plugin_wasm.h): Minimal C11 UI ABI v1 header reusable for other C guests.
- [build.sh](build.sh): Compiles `ui.wasm` with Clang and LLD (`--target=wasm32 -std=c11 -Oz -ffreestanding -nostdlib`, `--max-memory=131072`).

## Build and try locally

Requires Clang and LLD (tested with version 18) and the sibling `hexu-ui` checkout. Run from this directory (`examples/plugins/wasm-ui-c/`):

```sh
./build.sh
hexu plugin discover "$PWD" --json
cargo run --locked --manifest-path ../../../../hexu-ui/Cargo.toml --features wasm-plugins --bin hexu-ui -- --wasm-plugin "$PWD"
```

The preview reads [paseo-plugin.json](paseo-plugin.json) and loads `ui.wasm`. Press **Add one** to advance the counter.

## Related docs

- [Plugin examples](../README.md)
- [Write and ship a plugin](../../../docs/guides/writing-plugins.md)
- [WASM UI ABI v1 and verification](../../../docs/research/wasm-plugin-poc.md)
- Compare with [Wasm Counter (Rust)](../wasm-ui-rust/README.md) and [Wasm Counter (Dual UI + Server)](../wasm-poc/README.md)
