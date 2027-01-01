# WebAssembly plugin host proposal

A sandboxed adapter behind the [TPUI plugin interface](../../reference/plugin-interface.md#adapters) could load one portable Wasm module built from Rust, Go, Zig, C or AssemblyScript alongside existing Porffor clients. Evaluate wasmi and Wasmtime against the same request and rendering fixtures. Check component model support before choosing the ABI.

## Boundary and verification

1. Instantiate per plugin and host scope. Grant explicit host calls, memory limits and execution fuel. Keep filesystem, network, process launch and credentials unavailable by default.
2. Validate each imported operation against the caller and selected host. Keep settings writes, approval dialogs and Manager effects under existing policies.
3. Test traps, fuel exhaustion, malformed output, stale handles, scope changes and unloading with pending requests. Release subscriptions and reclaim memory before loading a replacement.
4. Compare action discovery and errors with native clients. Test the stock Paseo client entry separately. The mobile app consumes its own JavaScript bundle.

A guest sandbox covers only guest code. A server entry, native helper or harness launched separately needs its own execution policy.
