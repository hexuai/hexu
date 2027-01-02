# Wasm Counter (Rust)

Dependency-free `no_std` Rust WebAssembly UI plugin rendering an interactive counter screen in Hexu's experimental WASM UI ABI v1 preview host.

| Field | Value |
| --- | --- |
| **Plugin ID** | `wasm-ui-rust` |
| **Adapter pattern** | WASM UI ABI v1 (`wasm.abi: 1`, `wasm.ui: "ui.wasm"`) |
| **Supported hosts** | **Hexu** experimental WASM UI preview (`hexu-ui --features wasm-plugins`); not supported by upstream Paseo |
| **Manifest** | [paseo-plugin.json](paseo-plugin.json) (`requirements.paseo: ">=0.22.4"`, `wasm.abi: 1`) |
| **State** | In-memory `u32` counter starting at `0` on each preview launch |

## Entry points & metadata

Declaring `"wasm": { "abi": 1, "ui": "ui.wasm" }` selects the WASM ABI v1 UI host exclusively (no server role, no `managerActions`, and no script fallthrough).

- [paseo-plugin.json](paseo-plugin.json): Declares `id: "wasm-ui-rust"`, `requirements.paseo: ">=0.22.4"`, and `"wasm": { "abi": 1, "ui": "ui.wasm" }`.
- [counter.rs](counter.rs): Single-file `no_std` Rust (Edition 2024) guest exporting `hexu_input_v1` and `hexu_eval_v1`. Matches Hexu's compact generation-checked press message byte-for-byte without a JSON dependency (for general JSON input, see [wasm-poc](../wasm-poc/README.md)).
- [build.sh](build.sh): Compiles `ui.wasm` directly with `rustc` (`wasm32-unknown-unknown`, `opt-level=z`, `lto`, `--max-memory=131072`).

## Build and try locally

Requires Rust 1.101+ with `wasm32-unknown-unknown` and the sibling `hexu-ui` checkout. Run from this directory (`examples/plugins/wasm-ui-rust/`):

```sh
rustup target add wasm32-unknown-unknown
./build.sh
hexu plugin discover "$PWD" --json
cargo run --locked --manifest-path ../../../../hexu-ui/Cargo.toml --features wasm-plugins --bin hexu-ui -- --wasm-plugin "$PWD"
```

The preview reads [paseo-plugin.json](paseo-plugin.json) and loads `ui.wasm`. Press **Add one** to advance the counter.

## Related docs

- [Plugin examples](../README.md)
- [Write and ship a plugin](../../../docs/guides/writing-plugins.md)
- [WASM UI ABI v1 and verification](../../../docs/research/wasm-plugin-poc.md)
- Compare with [Wasm Counter (C)](../wasm-ui-c/README.md) and [Wasm Counter (Dual UI + Server)](../wasm-poc/README.md)
