# C11 counter screen

Build a freestanding screen with Clang and LLD (tested with version 18). No libc, SDK or system imports are needed. Run these commands in this directory with a checkout of the companion UI change.

```sh
./build.sh
cargo run --locked --manifest-path ../../../../hexu-ui/Cargo.toml --features wasm-plugins --bin hexu-ui -- --wasm-plugin "$PWD"
```

The preview reads [the manifest](paseo-plugin.json). Press **Add one** to advance the counter. Each preview starts at zero. The example accepts exactly the compact press event emitted by Hexu, including the generation. Use [hexu_plugin_wasm.h](hexu_plugin_wasm.h) to implement the same exports in another C guest.

See [ABI v1 and verification](../../../docs/research/wasm-plugin-poc.md).
