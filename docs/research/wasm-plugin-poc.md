# Portable plugin screens in Hexu

Use **opt-in Wasmi** for small event-driven screens. Keep the native TypeScript adapter. The [preview host](https://github.com/hexuai/hexu-ui/pull/46) renders guest trees using Hexu controls and retains them between events. Node runs a tool from the same bytes. Neither requires a daemon.

## Try it

Use sibling `hexu` and `hexu-ui` checkouts with companion changes. Build individually ([C11](../../examples/plugins/wasm-ui-c/README.md), [no_std Rust](../../examples/plugins/wasm-ui-rust/README.md), [Rust plus tool](../../examples/plugins/wasm-poc/README.md)) or together from the umbrella root on Linux (Rust 1.101, Clang/LLD 18, Node 22.24).

Build each once. Node tests every artifact including stale-action replay. Rust finds the rendered button, sends pointer down/up and checks updated text and subsequent rendering.

```sh
rustup target add wasm32-unknown-unknown
for example in wasm-ui-rust wasm-ui-c wasm-poc; do
  (cd "examples/plugins/$example" && ./build.sh)
done
node --test examples/plugins/wasm-poc/counter.test.ts
node examples/plugins/wasm-poc/server.ts 39 3

cd ../hexu-ui
cargo test --locked --features wasm-plugins --lib plugin_wasm::
for example in wasm-ui-rust wasm-ui-c wasm-poc; do
  HEXU_WASM_COUNTER="$PWD/../hexu/examples/plugins/$example" \
    cargo test --locked --lib --features wasm-plugins plugin_wasm::tests::counter_round_trip -- --ignored --exact
done
```

## ABI v1

Preview leaves [native discovery and loading](../reference/plugin-interface.md) unchanged. Platform dynamic linking resolves `paseo_plugin_eval` and `paseo_plugin_free`. Libraries exchange JSON with UI-process privileges. Background worker cooldown scales with cost (250 ms–60 s).

Extend `paseo-plugin.json` alongside `id`, `name`, `requirements` and any `managerActions`.

```json
{ "wasm": { "abi": 1, "ui": "ui.wasm", "server": "server.wasm" } }
```

Omit unused roles or share one file.

- Preview accepts explicit files or manifest directories. `wasm.ui` must be a regular sibling with simple ASCII filename. Failed loads never fall back to native code.
- Node selects `wasm.server`. `counter.add` returns a sum without mutating UI instances, hence its read-only declaration.

Core wasm32, no imports or start function. Calls are synchronous, serial and non-reentrant. Guests own both buffers. [C declarations](../../examples/plugins/wasm-ui-c/hexu_plugin_wasm.h)

| Export | Contract |
| --- | --- |
| `memory` | One linear memory. Offsets are unsigned byte indices. |
| `hexu_input_v1() -> i32` | Return a writable 16 KiB region. Host writes one UTF-8 JSON request without a terminator. |
| `hexu_eval_v1(len: i32) -> i64` | Read the request and return `(u64(offset) << 32) \| u32(length)`. Output remains valid through decoding, before the next evaluation. |

Allow 1 to 16,384 bytes each way. Reacquire memory after evaluation (growth invalidates views). Check length and range before decoding. No host pointers or guest allocator cross the boundary.

- **Render** · `{}` returns `gen` and one `screens` entry (`id`, `title`, `tree`). Allow `vstack`, `hstack`, `text`, `button` and `input`, ≤128 nodes and ≤8 nesting edges. Reject effects, extra surfaces and arbitrary styles.
- **Events** · `{"event":{"kind":"press","id":"increment","gen":0}}` increments only the current generation, yielding `Count: 1`. Changes use `"kind":"input"` with `id`, `value` and `gen`. Tiny guests require exact compact press encoding and key order. [Shared Rust](../../examples/plugins/wasm-poc/README.md) parses general JSON.
- **Discovery** · `{"method":"hexu.manifest"}` returns `output.methods` including `counter.add` and `output.tools` including `counter_add`. Tool `method` is `counter.add`. Embedded `inputSchema` matches the package action without filesystem access.
- **Node** · `{"method":"counter.add","input":{"count":39,"by":3}}` returns `{"output":{"count":42}}` or an `error` string. Reject unknown methods, invalid operands and overflow.

## Isolation and scope

**UI** · Wasmi eagerly validates ≤512 KiB modules with strict translation limits. Before instantiation, cap instances, tables and memories at one each (4,096 entries, 4 MiB linear memory). Disallowed growth traps. Guests see only requests, with no WASI, filesystem, environment, network or callbacks. Traps and malformed replies discard the instance and show persistent errors.

Input and evaluation exports share 200,000 fuel per evaluation. This excludes validation, JSON decoding and layout, so there is no 16.67 ms frame guarantee. Memory caps exclude translation and host allocations. Compile off the frame path. Before general installation, move evaluation to a cancelable worker with deadlines, cap aggregate resources and mediate each new capability independently.

**Standalone Node** · Fresh subprocess per call, two-second timeout, V8 memory/table flags, bounded messages, no imports. Only trusted host reads bundles. JS lacks Wasmi fuel. Direct JS helper blocks on infinite loops, so use known artifacts only. No daemon installation, permissions or registry.

## Linux measurements

[Guests](https://github.com/hexuai/hexu/tree/abe49153e1a70d09504178221c1f19cb7944e7ac/examples/plugins) and [UI tests](https://github.com/hexuai/hexu-ui/tree/c1aae24c09e5a19f39165741ea99ef11e19661bd/src) ran on one disposable Sortie VM (Ubuntu 24.04.5 x86-64, four vCPUs, 15 GiB RAM). A real preview window on virtual X showed 1 after one C click and 3 after three Rust clicks.

### Build and distribution

Median wall time of three serial builds each, excluding downloads and compiler preparation. Same interaction throughout. Only shared Rust includes a tool.

- Rust 1.101 · Size optimization, LTO, clean Cargo target each shared build.
- C11 · Clang/LLD 18.1.3 without libc.
- [Native counter](../../examples/plugins/wasm-poc/native/index.hexu.tsx) · SDK adapter bundled via esbuild 0.28.2 and Node 26.15.1, patched Porffor `ec1cba0c96b9730305f972ad7dff80225a51fd3b`, Clang `-Oz -s`.

| Artifact | Wall seconds (three runs) | Median | Raw bytes | Stripped bytes | gzip raw | gzip stripped |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| C11 UI | 0.08, 0.07, 0.07 | 0.07 s | 1,138 | 937 | 722 | 582 |
| Rust UI | 0.16, 0.15, 0.14 | 0.15 s | 26,311 | 4,290 | 9,473 | 2,220 |
| Rust UI + tool | 3.19, 3.06, 3.15 | 3.15 s | 82,645 | 64,371 | 32,136 | 28,035 |
| Native Linux UI | 15.27, 15.23, 16.26 | 15.27 s | 1,041,200 | 1,041,200 | 528,681 | 528,681 |

Tables predate tool discovery. With discovery the shared guest measured 87,445 bytes raw, 68,207 stripped, 33,486 compressed raw and 29,248 compressed stripped. In a separate VM the [server](https://github.com/hexuai/hexu-paseo/blob/250785042c284bcfedc96808a034a414c0c2d280/packages/server/src/server/plugins/wasm-server-host.ts) discovered both tool and RPC without fallback. Both returned 42 for 39 + 3. Earlier guests still used `managerActions`.

Use `wasm-strip` 1.0.34 and `gzip -9nc`. Tagged native builder produces stripped Linux ELF libraries, with no equivalent plugin executable. Windows DLLs and macOS dylibs need separate targets. Neither was timed. Avoid extrapolating Linux costs. All three Node jobs share one Linux-built file per Wasm guest.

### Screen and tool latency

Cells show p50/p95/p99. Loads differ, especially with warm filesystems.

- Unstripped Wasm · Create engine, validate/translate resident bytes, instantiate, resolve exports and drop instance.
- Stripped native · Open file and resolve symbols. Runtime initializes at first render.

| Guest | Load (ms) | Render (µs) | Press + render (µs) | Retained egui frame (µs) |
| --- | --- | --- | --- | --- |
| C11 UI | 0.049626 / 0.064422 / 0.120385 | 16.038 / 17.526 / 21.434 | 23.718 / 25.345 / 30.089 | 11.407 / 15.364 / 17.941 |
| Rust UI | 0.466435 / 0.509427 / 0.629535 | 11.635 / 11.828 / 11.941 | 19.046 / 19.496 / 24.611 | 15.377 / 18.203 / 21.409 |
| Rust UI + tool | 3.811100 / 3.918493 / 4.487720 | 105.532 / 112.915 / 122.209 | 144.785 / 153.355 / 161.563 | 11.341 / 11.560 / 15.763 |
| Native Linux UI | 0.154452 / 0.225093 / 0.260063 | 20.441 / 26.578 / 37.425 | 30.544 / 34.755 / 50.021 | Unmeasured |

Optimized tests index sorted samples at `floor(n * p)`. After 10 warmups, measure 100 Wasm loads and 2,000 calls/operation. Across 100 native processes report first-load percentiles and medians of per-process render/event percentiles.

Render includes guest work and decoding. Press includes event construction and updated tree. Native uses standard open-screen context. Tiny guests match one message, shared Rust parses JSON. Results apply only to these implementations.

Retained headless egui paints exclude guest calls, GPU submission, display latency and unrelated app work. Both raw and stripped guests passed clicks. Final render/press fuel was 6,135/9,613 (C), 2,748/5,307 (small Rust), 116,193/153,315 (shared Rust). A deliberate loop displayed a stopped-plugin error in desktop preview.

Node 22.24 `counter.add` (39 + 3)

- Warm JS · 4.637/9.590/12.544 µs (10 warmups, 2,000 calls)
- Isolated handler including startup · 87.524/111.529/117.540 ms (three warmups, 50 calls)

Keep subprocesses off the UI path. For frequent calls consider disposable workers preserving timeouts and per-request isolation.

### Desktop build cost

Same Linux checkout, Rust toolchain and cached dependencies, without optional terminal library. Touch `src/lib.rs` before each `cargo build --locked --profile bench-fast --bin hexu-ui -j4`, first without then with `--features wasm-plugins`. Logs show only `hexu-ui` rebuilt. This profile disables LTO. Shipping uses fat LTO.

| Feature | Wall time | User + system CPU | ELF bytes | After GNU strip |
| --- | ---: | ---: | ---: | ---: |
| Off | 179.76 s | 451.22 s | 171,957,256 | 105,435,128 |
| On | 175.39 s | 452.13 s | 175,266,448 | 106,992,120 |

Preview added 3,309,192 bytes raw and 1,556,992 (+1.48%) stripped. One warm pair (+0.91 s CPU, −4.37 s wall, likely wall-time noise) excludes initial interpreter compilation. Release size and startup unmeasured. Defaults omit Wasmi.

### Reproduce the measurements

From the umbrella root, put `esbuild` on PATH. Set `BUILDER` to the [tagged builder](https://github.com/hexuai/hexu-server/blob/ce516effaf58c3d181243cb6ced83cba8fcb4d16/scripts/build-porffor-plugin-so.mjs) and `PORF_ENTRY` to its prepared patched Porffor `runtime/index.js`. **Load only trusted native libraries. They execute in the timing test process.**

```sh
export PORF_ENTRY
CC=clang node "$BUILDER" examples/plugins/wasm-poc/native/index.hexu.tsx /tmp/counter.so
cd ../hexu-ui
for example in wasm-ui-c wasm-ui-rust wasm-poc; do
  HEXU_WASM_COUNTER="$PWD/../hexu/examples/plugins/$example" \
    cargo test --locked --profile bench-fast --features wasm-plugins --lib \
      plugin_wasm::tests::counter_timings -- --ignored --exact --nocapture
done
HEXU_NATIVE_COUNTER=/tmp/counter.so cargo test --locked --profile bench-fast --features wasm-plugins \
  --lib plugin_wasm::tests::native_timings -- --ignored --exact --nocapture
```

## Runtime choice and migration

[Wasmi](https://github.com/wasmi-labs/wasmi) supplies a fuel-metered Rust interpreter. Validation and portable dispatch ship without native codegen, memory64 or text parsing. Core targets Linux, Windows, macOS and wasm32. The browser build passed type checking with the feature. The preview switch is desktop-only. Browser integration needs byte sourcing, scheduling and download/nested interpretation measurements.

Consider [Wasmtime](https://docs.wasmtime.dev/stability-platform-support.html) for CPU-heavy tools or Component Model support. It offers Cranelift, Winch, Pulley, [fuel/epoch interruption](https://docs.wasmtime.dev/examples-interrupting-wasm.html) and [store limits](https://docs.wasmtime.dev/api/wasmtime/struct.StoreLimitsBuilder.html). Even interpreted Pulley bytecode needs compilation. Shipping compilers for short handlers seems excessive. [Feature trimming](https://docs.wasmtime.dev/examples-minimal.html) or precompilation could help. Wasmtime size and performance deltas remain unmeasured.

| Authoring route | Fit for this contract |
| --- | --- |
| [Rust](https://doc.rust-lang.org/rustc/platform-support/wasm32-unknown-unknown.html) | First SDK target. Use a fixed buffer for tiny screens or typed JSON for complex state. The standard library target can be import-free. |
| C11 | Smallest measured artifact. Keep the header, bounds checks and exact response tests. More manual memory and encoding work. |
| [AssemblyScript](https://www.assemblyscript.org/introduction.html) | A TypeScript-like language with static Wasm types. Port pure reducers explicitly and audit allocator, abort imports and string conversion. Existing React and npm code needs adaptation. |
| [QuickJS in Wasm](https://github.com/justjake/quickjs-emscripten) | Bundle transpiled JavaScript with an interpreter and a narrow adapter. Test startup, memory and fuel before promising compatibility. Node APIs and TSX hooks still need a host implementation. |
| [ComponentizeJS](https://github.com/bytecodealliance/ComponentizeJS) | Packages JavaScript and SpiderMonkey behind a WIT world. A component needs a different host or adapter. The embedded engine alone exceeds this PoC's module limit. |
| [TinyGo](https://tinygo.org/docs/guides/webassembly/wasm/) | Useful for Go authors. The browser target normally expects JS helpers. Require an import audit and measure runtime initialization, allocation and collection with a freestanding build. |

1. Preview explicit packages against identical host conformance tests, then generate typed JSON subset bindings.
2. Retain TypeScript until opt-in ports match events, state, errors and capability decisions.
3. Before mediated RPC, define per-method authorization, request IDs, cancellation and stale-response handling.
4. Reconsider component runtimes if real plugins need richer interfaces.
