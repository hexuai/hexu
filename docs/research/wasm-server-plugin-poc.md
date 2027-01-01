# WASM server plugins

[Rust](../../examples/plugins/wasm-server-rust/) and [C11](../../examples/plugins/wasm-server-c/) each expose two tools and two RPCs over a persistent tally. One wasm32 build per guest spans supported OSes on the [pinned hexu-paseo Node/Bun host](https://github.com/hexuai/hexu-paseo/tree/250785042c284bcfedc96808a034a414c0c2d280/packages/server/src/server/plugins). **Manifest version alone cannot establish support. The native-only daemon lacks this engine.**

## Run an example

From the hexu root, build either or both guests using stable Rust or wasm32 Clang with LLVM linker.

```sh
rustup target add wasm32-unknown-unknown
examples/plugins/wasm-server-rust/build.sh
examples/plugins/wasm-server-c/build.sh
```

Install by absolute path on an isolated, plugin-enabled test daemon (here `hexud` alias, port 6778).

```sh
hexud --host localhost:6778 plugin install "$PWD/examples/plugins/wasm-server-rust"
hexud --host localhost:6778 plugin install "$PWD/examples/plugins/wasm-server-c"
hexud --host localhost:6778 plugin ls
```

Enable interactive session tools. On fresh install, `rust_tally_add` with `{"by":3}` then `rust_tally_read` with `{}` both return 3 and `nowMs`. C’s `c_` tools count independently. Increments require integers 1–1,000,000. Totals survive reload and cannot exceed 4,294,967,295.

Ship `paseo-plugin.json` with the module. Recipients need no compiler, build command or dependency installation.

## Pair a UI and server

Share package ID and ABI. Use root-relative paths with forward slashes. Omit absent roles. Keep `managerActions` top-level.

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

Either role accepts Rust or C. Local UI and server hosts instantiate their respective roles separately, without shared memory. Buttons need explicit supported client actions for daemon RPCs.

Both paths may name one import-free module distinguishing UI requests from those with `method`. If discovery returns an error, the server registers `managerActions` with `rpc: true` and an `input` schema. Via this fallback, [shared counter](https://github.com/hexuai/hexu/pull/440) `counter.add` returned `{"count":42}` for `{"count":39,"by":3}`. Server imports require separate files.

## Server ABI v1

Manifest-selected core wasm32 requires numeric signatures, no start function and one exported unshared `memory`. Guests own both buffers. See [C declarations](../../examples/plugins/wasm-server-c/hexu_server_wasm.h).

1. `hexu_input_v1() -> i32` returns an address with ≥16,384 writable bytes.
2. Host writes compact UTF-8 JSON without a terminator and synchronously calls `hexu_eval_v1(len: i32) -> i64`.
3. Return `(u64(pointer) << 32) | u32(length)`. Host reads current memory before calling again. Each direction allows 1 to 16,384 bytes.
4. Persist during calls. Orderly unload invokes optional `hexu_server_shutdown() -> void` best-effort.

Initial `{"method":"hexu.manifest"}` response registering an RPC and interactive tool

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

- Discovery allows 32 method names and 32 tools. Tool methods also register as RPCs. Host schema validation covers both routes. Standalone methods validate their own inputs.
- Reserve `hexu.`. Tool names start with a letter and allow ≤64 lowercase ASCII letters, digits or underscores.
- Use flat named string, number, integer or boolean properties with optional descriptions. Only `required`, `additionalProperties: false`, numeric `minimum`/`maximum` and string `maxLength` are supported. No arbitrary patterns or schema references.
- Send `{"method":"tally.add","input":{"by":3}}` in that order. Examples match both compact shapes directly. Parse JSON for complex inputs.
- Return exactly one field, e.g. `{"output":{"count":3}}` or `{"error":"Invalid tally request"}`. Maximum output depth 32. RPCs return output directly, tools serialize to text.

### Optional imports from env

Import only needed functions. Arguments are i32, pointers and lengths address guest bytes.

| Function | Result |
| --- | --- |
| `hexu_host_log(level, ptr, len)` | No return. Levels 0 through 3 mean debug, info, warning and error. Up to eight 1,024-byte entries per evaluation. |
| `hexu_host_now_ms()` | i64 Unix time in milliseconds. |
| `hexu_host_kv_get(key, len, out, capacity)` | i32 bytes copied, -1 for missing, -2 for insufficient capacity. |
| `hexu_host_kv_set(key, len, value, size)` | i32 zero stages a UTF-8 value for this call. Invalid spans or quota violations fail the call. |

**All installation users share storage. Keep secrets out of storage and logs.** Per configured plugin ID, allow 64 entries totaling ≤65,536 serialized bytes. UTF-8 keys take 1–128 bytes, values ≤4,096.

Calls run serially. Only successful calls atomically replace `wasm-kv.json` in plugin data. Validation, discovery, errors, traps and shutdown never commit.

## Security boundary

Review packages and tool descriptions before enabling. Guest limits neither cap total engine RSS nor protect against engine vulnerabilities.

- WASM bypasses script/native compilers. Reject manifest build commands and server paths resolving outside the package. Other plugin trust models remain unchanged.
- Only a disposable per-plugin child engine instantiates guests. Four installation/clock imports, ≤128 calls per evaluation. No WASI, filesystem, network, shell, daemon session or arbitrary host RPC imports.
- Limit modules to 512 KiB, declared memory maximum to 64 pages (4 MiB) and one optional bounded function table to 4,096 entries. Check spans against live memory. Reject malformed responses and invalid UTF-8.
- Allow three seconds for child startup and first reply, one second per subsequent evaluation or shutdown. Exclude queueing and host disk I/O. Limit outstanding calls to 32 per instance. Traps/timeouts terminate the child. Next call may restart from loaded bytes.
- RPCs require `daemon.manage`. Interactive tools retain session attachment, disabled-tool and caller permission checks. Stopping or replacing instances revokes bindings.

## Linux measurements

One x86-64 Sortie VM, four vCPUs, Ubuntu 24.04, Node 22.24.0, Rust 1.101.0, Clang 18.1.3. Times include host validation, IPC, guest execution and count verification.

| Guest | File bytes | Cold load p50 | Read p50 / p95 | Add p50 / p95 | Child RSS |
| --- | ---: | ---: | ---: | ---: | ---: |
| Rust | 3,207 | 35.90 ms | 58.30 / 92.18 µs | 601.54 / 921.31 µs | 56,500 KiB |
| C11 | 1,997 | 36.41 ms | 53.78 / 105.30 µs | 466.42 / 631.07 µs | 56,836 KiB |

- Cold load · 11 fresh children via `PluginRuntime.startPlugin`, initialized runtime, warm filesystem cache.
- `PluginRuntime.callTool` · 200 warmup reads, 2,000 sequential reads, 200 increments including logging and synchronized writes. Host load and disk latency affect timing.
- Post-call procfs `VmRSS` includes shared pages, excludes parent daemon. Isolation accounts for most resident memory.

Only WASM guests were measured. The supplied native AOT comparison is ~30–46 MB per OS-specific server plugin.

### Reproduce

Follow the [examples workflow](../../.github/workflows/wasm-server-examples.yml) for host revision, workspace installation and dependency build. Place that checkout at `../hexu-paseo`. Build both guests above. Run from the hexu root.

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

The [benchmark](../../examples/plugins/wasm-server-bench.ts) uses temporary storage and accepts `HEXU_PASEO_DIR` for alternate checkouts. For the optional shared-file test, point `HEXU_WASM_SHARED` at a built dual-role counter package.
