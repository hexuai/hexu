# Rust counter screen

Build a dependency-free `no_std` screen. Run these commands in this directory with Rust 1.101 and a checkout of the companion UI change.

```sh
rustup target add wasm32-unknown-unknown
./build.sh
cargo run --locked --manifest-path ../../../../hexu-ui/Cargo.toml --features wasm-plugins --bin hexu-ui -- --wasm-plugin "$PWD"
```

The preview reads [the manifest](paseo-plugin.json). Press **Add one** to advance the counter. Each preview starts at zero. The example matches Hexu's compact press message byte for byte to avoid a JSON dependency. For general JSON input, use the [shared Rust guest](../wasm-poc/README.md).

See [ABI v1 and verification](../../../docs/research/wasm-plugin-poc.md).
