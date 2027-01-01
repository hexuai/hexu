# WASM server plugins

The [Rust](../../examples/plugins/wasm-server-rust/) and [C11](../../examples/plugins/wasm-server-c/) examples each expose two tools and two RPCs backed by a persistent tally. One wasm32 binary runs on any supported OS with the [hexu-paseo Node or Bun host](https://github.com/maci0/hexu-paseo/tree/250785042c284bcfedc96808a034a414c0c2d280/packages/server/src/server/plugins). The native-only daemon lacks this engine. The version requirement in the manifest alone does not establish host support.

## Run an example

Use an isolated test daemon with plugin support enabled. From the hexu checkout, build either package or both. Rust needs a stable toolchain. C needs Clang with wasm32 support and the LLVM linker.

```sh
rustup target add wasm32-unknown-unknown
examples/plugins/wasm-server-rust/build.sh
examples/plugins/wasm-server-c/build.sh
```

Install each local directory by absolute path on the test daemon. These commands assume the backend CLI alias `hexud` and a daemon listening on port 6778.

```sh
hexud --host localhost:6778 plugin install "$PWD/examples/plugins/wasm-server-rust"
hexud --host localhost:6778 plugin install "$PWD/examples/plugins/wasm-server-c"
hexud --host localhost:6778 plugin ls
```

Open an interactive session with tools enabled. Call `rust_tally_add` with `{"by":3}` and `rust_tally_read` with `{}`. On a fresh installation both return a count of 3 plus `nowMs`. The C tools use the prefix `c_` and have an independent tally. Each increment must be an integer from 1 to 1,000,000. The total cannot exceed 4,294,967,295. Reloading preserves it.

Distribute `paseo-plugin.json` and the built module together. No compiler, build command or runtime dependency installation is needed on the receiving daemon.

## Pair a UI and server

Both roles share one package ID and ABI version. Keep `managerActions` at the top level. Paths use forward slashes relative to the package root. Omit a role when it is absent.

```json
{
  "id": "tally",
  "name": "Tally",
  "description": "Track a shared count.",
  "requirements": { "paseo": ">=0.22.4" },
  "wasm": { "abi": 1, "ui": "ui.wasm", "server": "server.wasm" },
  "managerActions": {
    "tally.read": {
      "rpc": true,
      "title": "Read the tally",
      "effect": "read",
      "input": { "type": "object", "properties": {}, "additionalProperties": false }
    }
  }
}
```

Either role can use Rust or C. The UI host loads the screen locally. The server host loads only the server role. The two instances never share memory. Pairing files does not automatically bind a button to an RPC. The UI must use a supported client action to reach the daemon.

For a single file, set both paths to the same module. It must be import-free for the UI and distinguish UI requests from requests with a `method`. If this shared module returns an error for discovery, the server registers the top-level `managerActions` entries with `rpc: true` and an `input` schema. The [shared counter](https://github.com/maci0/hexu/pull/440) using this fallback returned `{"count":42}` for `counter.add` with `{"count":39,"by":3}`. Use separate files for server imports.

## Server ABI v1

Use a core wasm32 module with numeric function signatures, no start function and one exported, unshared `memory`. The manifest selects the ABI. The guest owns both buffers. See the [C header](../../examples/plugins/wasm-server-c/hexu_server_wasm.h) for declarations.

1. `hexu_input_v1() -> i32` returns the address of at least 16,384 writable bytes.
2. The host writes compact UTF-8 JSON with no terminator and calls `hexu_eval_v1(len: i32) -> i64` synchronously.
3. Return `(u64(pointer) << 32) | u32(length)`. The host reads from the current memory before the next call. Both messages must be 1 to 16,384 bytes.
4. On orderly unload the host calls `hexu_server_shutdown() -> void` if present. Cleanup is best effort. Persist changes during calls.

The first request is `{"method":"hexu.manifest"}`. A minimal response registering an RPC and an interactive tool looks like this.

```json
{
  "output": {
    "methods": ["tally.read"],
    "tools": [{
      "name": "tally_read",
      "method": "tally.read",
      "description": "Read the tally.",
      "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
    }]
  }
}
```

Discovery accepts up to 32 method names and 32 tools. Tool methods also register as RPCs. The host validates both entry points against the tool schema. A method listed alone validates its own input. The `hexu.` namespace is reserved. Tool names use lowercase ASCII letters, digits and underscores, start with a letter and have a 64-character limit.

Tool input schemas describe a flat object with named string, number, integer or boolean properties. The allowed constraints are `required`, `additionalProperties: false`, numeric `minimum` and `maximum`, and string `maxLength`. Property descriptions are optional. The host excludes arbitrary patterns and schema references.

Calls use `{"method":"tally.add","input":{"by":3}}` in that order. Reply with exactly one field, either `{"output":{"count":3}}` or `{"error":"Invalid tally request"}`. The host returns the output directly for RPCs and serializes it as tool text. Outputs are limited to 32 levels of nesting. The examples match the two compact request shapes directly. Use a JSON parser for more complex inputs.

### Optional imports from env

All arguments are i32. Each pointer and its byte length refer to guest memory. Import only the functions a module needs.

| Function | Result |
| --- | --- |
| `hexu_host_log(level, ptr, len)` | No return. Levels 0 through 3 mean debug, info, warning and error. Up to eight 1,024-byte entries per evaluation. |
| `hexu_host_now_ms()` | i64 Unix time in milliseconds. |
| `hexu_host_kv_get(key, len, out, capacity)` | i32 bytes copied, -1 for missing, -2 for insufficient capacity. |
| `hexu_host_kv_set(key, len, value, size)` | i32 zero stages a UTF-8 value for this call. Invalid spans or quota violations fail the call. |

Keys use 1 to 128 UTF-8 bytes and values use at most 4,096. The store allows 64 entries and 65,536 serialized bytes per configured plugin ID. Calls run serially. Only successful calls commit the snapshot by atomic replacement of `wasm-kv.json` in the plugin data directory. Validation, discovery, errors, traps and shutdown cannot commit changes. All users of that installation share the store. Keep secrets out of it and the logs.

## Security boundary

- The daemon bypasses the source and native plugin compilers for WASM packages. It rejects manifest build commands and server paths that resolve outside the package. Existing script and native plugins retain their own trust model.
- Each server plugin gets a disposable child process. Only its engine instantiates guest code. The guest has no WASI, filesystem, network, shell, daemon session or arbitrary host RPC import. The four permitted imports are scoped to the current installation or clock. The host allows 128 import calls per evaluation.
- The maximum module size is 512 KiB. Declare a memory maximum of at most 64 pages (4 MiB) and at most one bounded function table with 4,096 entries. The host checks byte spans against the live memory and rejects invalid UTF-8 and malformed responses.
- A new child has three seconds to start and answer. Subsequent evaluations and shutdown have one second each. Up to 32 calls can be outstanding per instance. A trap or deadline ends that child. The next call can start a fresh instance from the loaded bytes. Queueing and host disk I/O are outside the execution deadline.
- RPCs require `daemon.manage`. Interactive tools use the existing session attachment, disabled-tool and caller permission checks. A stopped or replaced instance loses its tool bindings.
- These limits constrain guest code. They do not cap all engine RSS or protect against engine vulnerabilities. Review packages before enabling them, including the tool descriptions they publish.

## Linux measurements

One four-vCPU x86-64 Sortie VM ran Ubuntu 24.04, Node 22.24.0, Rust 1.101.0 and Clang 18.1.3. Results include host validation, IPC, guest execution and checking the returned count.

| Guest | File bytes | Cold load p50 | Read p50 / p95 | Add p50 / p95 | Child RSS |
| --- | ---: | ---: | ---: | ---: | ---: |
| Rust | 3,207 | 35.90 ms | 58.30 / 92.18 µs | 601.54 / 921.31 µs | 56,500 KiB |
| C11 | 1,997 | 36.41 ms | 53.78 / 105.30 µs | 466.42 / 631.07 µs | 56,836 KiB |

Cold load measures 11 fresh child launches through `PluginRuntime.startPlugin` in an initialized runtime with a warm filesystem cache. After 200 warmup reads, the script times 2,000 sequential read calls and 200 increments through `PluginRuntime.callTool`. Increments include a log entry and a synchronized file write. The script reads the child's `VmRSS` from Linux procfs after the calls. This snapshot includes shared pages and excludes the parent daemon. Timing varies with host load and disk latency.

The native AOT deployment reference is roughly 30 to 46 MB per OS-specific server plugin. That range is a size comparison supplied for this investigation. This run measured only the two WASM guests. The isolated process accounts for most of the resident memory.

### Reproduce

Use the [examples workflow](../../.github/workflows/wasm-server-examples.yml) for the pinned host revision, workspace install and dependency build. With that checkout at `../hexu-paseo`, build both guests as above. Run these commands from the hexu root.

```sh
export HEXU_WASM_EXAMPLES="$PWD/examples/plugins"
(
  cd ../hexu-paseo
  ./node_modules/.bin/tsc -p packages/server/tsconfig.server.json --incremental false
  cd packages/server
  ../../node_modules/.bin/vitest run src/server/plugins/wasm-server
)
node --experimental-strip-types examples/plugins/wasm-server-bench.ts
```

The [benchmark](../../examples/plugins/wasm-server-bench.ts) uses a temporary store. Set `HEXU_PASEO_DIR` for a different server checkout. The optional shared-file test also needs `HEXU_WASM_SHARED` pointing to a built dual-role counter package.
