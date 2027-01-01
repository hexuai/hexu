# One counter module, two hosts

Use Rust 1.101, Node 22.24 and the companion UI checkout. Run in this directory.

```sh
rustup target add wasm32-unknown-unknown
./build.sh
node server.ts 39 3
cargo run --locked --manifest-path ../../../../hexu-ui/Cargo.toml --features wasm-plugins --bin hexu-ui -- --wasm-plugin "$PWD"
```

The tool prints `{"count":42}`. Click **Add one** in the preview to move from zero to one. [The manifest](paseo-plugin.json) points both roles at the same bytes. The UI retains its own instance. The Node handler runs each tool request in a fresh subprocess with a two-second deadline.

This is a standalone preview. It does not install the plugin or register tools with a running daemon. The [research report](../../../docs/research/wasm-plugin-poc.md) covers verification, the ABI and the native comparison.
