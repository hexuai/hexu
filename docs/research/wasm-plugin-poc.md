# Portable plugin screens in Hexu

Use **Wasmi behind an opt-in feature** for small, event-driven screens. Keep the native adapter for existing TypeScript plugins. The [preview host](https://github.com/maci0/hexu-ui/pull/46) renders a guest's tree with Hexu controls and retains it between events. A second host runs a tool from the same bytes in Node. Neither needs a live daemon.

## Try it

Use sibling `hexu` and `hexu-ui` checkouts with the companion changes. The [C11 screen](../../examples/plugins/wasm-ui-c/README.md), [no_std Rust screen](../../examples/plugins/wasm-ui-rust/README.md) and [Rust screen plus tool](../../examples/plugins/wasm-poc/README.md) have individual build instructions.

For all three, start at the umbrella repository root on Linux with Rust 1.101, Clang and LLD 18, and Node 22.24. This builds each guest once. The Node suite exercises every artifact, including replaying a stale action. The Rust test locates the rendered button, sends pointer down and up, checks the updated text and verifies a subsequent render.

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

The existing [plugin interface](../reference/plugin-interface.md) carries JSON between a native library and the host. The loader uses platform dynamic linking and resolves `paseo_plugin_eval` and `paseo_plugin_free`. Its worker throttles background runs according to their cost, with a 250 ms to 60 s cooldown. The library runs with the privileges of the UI process. The Wasm preview leaves that loader and its discovery rules alone.

Add this experimental block to `paseo-plugin.json`, alongside `id`, `name`, `requirements` and any `managerActions`.

```json
{ "wasm": { "abi": 1, "ui": "ui.wasm", "server": "server.wasm" } }
```

Omit unused roles. Both can reference the same file. The preview accepts an explicit file or a directory with a manifest. It selects only `wasm.ui`, a regular sibling file with a simple ASCII filename. A failed load never falls back to native code. The example Node handler selects `wasm.server`. Its manifest declares a read-only action because `counter.add` returns a sum without changing any UI instance.

Use a core wasm32 module with no imports or start function. The [C header](../../examples/plugins/wasm-ui-c/hexu_plugin_wasm.h) declares the two functions. The guest owns both buffers. Calls are synchronous, serial and non-reentrant.

| Export | Contract |
| --- | --- |
| `memory` | One linear memory. Offsets are unsigned byte indices. |
| `hexu_input_v1() -> i32` | Return a writable 16 KiB region. Host writes one UTF-8 JSON request without a terminator. |
| `hexu_eval_v1(len: i32) -> i64` | Read the request and return `(u64(offset) << 32) \| u32(length)`. Output remains valid through decoding, before the next evaluation. |

Each direction allows 1 to 16,384 bytes. Read memory again after evaluation, since growth can invalidate views. Validate the length and range before decoding. No host pointers or guest allocator cross the boundary.

- An initial `{}` returns `gen` and one entry in `screens` with `id`, `title` and `tree`. Nodes can be `vstack`, `hstack`, `text`, `button` or `input`. The preview rejects effects, extra surfaces, arbitrary styles, more than 128 nodes and nesting beyond eight edges.
- A click sends `{"event":{"kind":"press","id":"increment","gen":0}}`. The counter increments only for the current generation. Its next tree shows `Count: 1`. An input change uses `"kind":"input"` with `id`, `value` and `gen`. The two tiny guests match the exact compact press encoding shown here, including key order. Use the shared Rust example for general JSON decoding.
- For discovery, `{"method":"hexu.manifest"}` returns `output.methods` containing `counter.add` and `output.tools` containing `counter_add`. The tool's `method` is `counter.add` and its `inputSchema` matches the package action. The [shared guest](../../examples/plugins/wasm-poc/README.md) embeds this schema without filesystem access.
- The Node tool receives `{"method":"counter.add","input":{"count":39,"by":3}}` and returns `{"output":{"count":42}}` or an `error` string. It rejects unknown methods, invalid operands and overflow.

## Isolation and scope

The UI bounds modules at 512 KiB and validates eagerly with Wasmi's strict translation limits. Before instantiation it installs limits of one instance, one table with 4,096 entries and one memory of at most 4 MiB. Disallowed growth traps. No WASI, filesystem, environment, network or callback is linked. The guest sees just the supplied request. Each evaluation gets 200,000 fuel shared by the input and evaluation exports. A trap or malformed reply discards the instance and shows a persistent error.

Fuel bounds guest execution. It does not time module validation, JSON decoding or layout, or promise a 16.67 ms deadline. The memory limit applies to guest linear memory, excluding translation and host allocations. Keep compilation off the normal frame path. Before general installation, move evaluations to a worker with cancellation and a deadline, cap aggregate plugin resources, and mediate each additional capability independently.

The standalone Node handler runs one fresh subprocess per call with a two-second timeout, V8 memory and table flags, no imports, and bounded messages. Only the trusted host reads the bundle. The JS API has no Wasmi fuel counter. The direct JS test helper is for known artifacts and would block on an infinite loop. This example does not implement daemon installation, permissions or a server registry.

## Linux measurements

One disposable Sortie VM, Ubuntu 24.04.5 x86-64, four virtual CPUs, 15 GiB RAM. The [example sources](https://github.com/maci0/hexu/tree/abe49153e1a70d09504178221c1f19cb7944e7ac/examples/plugins) ran against [the UI host and tests](https://github.com/maci0/hexu-ui/tree/c1aae24c09e5a19f39165741ea99ef11e19661bd/src). Both small guests also ran in a real preview window on a virtual X display. One C click showed 1 and three Rust clicks showed 3.

### Build and distribution

Wall times are medians of three serial builds per example with downloads and compiler preparation excluded. The shared guest starts with a clean Cargo target each time. Rust 1.101 uses size optimization and LTO. Clang and LLD 18.1.3 build C11 without libc. The [matching native counter](../../examples/plugins/wasm-poc/native/index.hexu.tsx) bundles the SDK adapter with esbuild 0.28.2 and Node 26.15.1, uses patched Porffor `ec1cba0c96b9730305f972ad7dff80225a51fd3b` and links with Clang at `-Oz -s`. This compares deployment paths for the same interaction. Only the shared Rust guest also includes a tool.

| Artifact | Wall seconds (three runs) | Median | Raw bytes | Stripped bytes | gzip raw | gzip stripped |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| C11 UI | 0.08, 0.07, 0.07 | 0.07 s | 1,138 | 937 | 722 | 582 |
| Rust UI | 0.16, 0.15, 0.14 | 0.15 s | 26,311 | 4,290 | 9,473 | 2,220 |
| Rust UI + tool | 3.19, 3.06, 3.15 | 3.15 s | 82,645 | 64,371 | 32,136 | 28,035 |
| Native Linux UI | 15.27, 15.23, 16.26 | 15.27 s | 1,041,200 | 1,041,200 | 528,681 | 528,681 |

The timing tables use the pinned sources above, before tool discovery. With discovery, the shared guest measured 87,445 bytes raw, 68,207 stripped, 33,486 compressed raw and 29,248 compressed after stripping. In a separate VM check, the [server host](https://github.com/maci0/hexu-paseo/blob/250785042c284bcfedc96808a034a414c0c2d280/packages/server/src/server/plugins/wasm-server-host.ts) loaded the guest without the package action fallback. Both the discovered tool and the RPC returned 42 for 39 plus 3. The earlier guest still worked through `managerActions`.

Use `wasm-strip` 1.0.34 and `gzip -9nc`. The native builder already strips its output. The tagged builder produces an ELF shared object on Linux. Windows DLL and macOS dylib builds require separate targets and were not timed. The plugin is a library, so there is no equivalent native plugin executable. Do not multiply the Linux measurement to predict other OS build costs. The Wasm workflow distributes one Linux-built file per guest to all three Node jobs.

### Screen and tool latency

Each cell gives p50 / p95 / p99. Use the unstripped Wasm files and the native builder's stripped library. Each Wasm load creates an engine, validates and translates resident bytes, instantiates the guest, resolves exports and drops the instance. Native load opens a file and resolves symbols. Native runtime initialization waits for the first render. These phases are different, especially on a warm filesystem.

| Guest | Load (ms) | Render (µs) | Press + render (µs) | Retained egui frame (µs) |
| --- | --- | --- | --- | --- |
| C11 UI | 0.049626 / 0.064422 / 0.120385 | 16.038 / 17.526 / 21.434 | 23.718 / 25.345 / 30.089 | 11.407 / 15.364 / 17.941 |
| Rust UI | 0.466435 / 0.509427 / 0.629535 | 11.635 / 11.828 / 11.941 | 19.046 / 19.496 / 24.611 | 15.377 / 18.203 / 21.409 |
| Rust UI + tool | 3.811100 / 3.918493 / 4.487720 | 105.532 / 112.915 / 122.209 | 144.785 / 153.355 / 161.563 | 11.341 / 11.560 / 15.763 |
| Native Linux UI | 0.154452 / 0.225093 / 0.260063 | 20.441 / 26.578 / 37.425 | 30.544 / 34.755 / 50.021 | Unmeasured |

After 10 warmups, the optimized test times 100 Wasm loads and 2,000 calls per operation. For native, repeat the timing test in 100 processes. Report percentiles of first loads and the median of each per-process render and event percentile. Index sorted samples at `floor(n * p)`. Render includes guest work and decoding. Press includes event construction and the new tree. Native receives its standard open-screen context. The two tiny guests handle one exact message while the shared guest parses JSON. These numbers apply only to these implementations.

The retained measurement paints the tree in headless egui with no guest calls. It excludes GPU submission, display latency and unrelated application work. Both raw and stripped Wasm artifacts passed the click test. Final render / press fuel was 6,135 / 9,613 for C, 2,748 / 5,307 for small Rust, and 116,193 / 153,315 for shared Rust. A deliberately looping guest also produced a visible stopped-plugin error in the desktop preview.

On Node 22.24, calling `counter.add` with 39 and 3 took 4.637 / 9.590 / 12.544 µs in a warm JS instance (2,000 calls after 10 warmups). The actual isolated handler took 87.524 / 111.529 / 117.540 ms including process startup (50 calls after three warmups). Keep this process boundary off the UI path. Consider a disposable worker pool for higher call rates, retaining timeouts and per-request isolation.

### Desktop build cost

Both Linux builds used the same checkout, Rust toolchain and cached dependency artifacts. After touching `src/lib.rs`, run `cargo build --locked --profile bench-fast --bin hexu-ui -j4` once without the feature and once with `--features wasm-plugins`. Both logs show only `hexu-ui` recompiling. The optional terminal library was absent in both. The no-LTO profile differs from the shipping fat-LTO build.

| Feature | Wall time | User + system CPU | ELF bytes | After GNU strip |
| --- | ---: | ---: | ---: | ---: |
| Off | 179.76 s | 451.22 s | 171,957,256 | 105,435,128 |
| On | 175.39 s | 452.13 s | 175,266,448 | 106,992,120 |

Enabling the preview added 3,309,192 bytes before stripping and **1,556,992 bytes (+1.48%)** after stripping. The single warm pair shows 0.91 s more CPU and 4.37 s less wall time. Treat the wall difference as noise. The pair excludes first-time interpreter compilation. Release size and startup remain unmeasured. Default builds do not link Wasmi.

### Reproduce the measurements

Use a prepared copy of the [tagged plugin builder](https://github.com/maci0/hexu-server/blob/ce516effaf58c3d181243cb6ced83cba8fcb4d16/scripts/build-porffor-plugin-so.mjs) with its patched Porffor checkout. Put `esbuild` on PATH. From the umbrella root, set `BUILDER` to that script and `PORF_ENTRY` to the prepared compiler's `runtime/index.js`.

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

Only load a native library you trust. The native timing test executes it inside the test process.

## Runtime choice and migration

[Wasmi](https://github.com/wasmi-labs/wasmi) offers a Rust interpreter with fuel metering. The feature uses validation and portable dispatch without a native code generator, memory64 or a text parser in the shipped binary. The portable core targets Linux, Windows, macOS and wasm32. The browser build was type-checked with the feature. The preview switch is desktop-only. A browser integration would need a byte source, scheduling and measurements of download size and nested interpretation.

[Wasmtime](https://docs.wasmtime.dev/stability-platform-support.html) offers Cranelift and Winch compilation, the Pulley interpreter, [fuel or epoch interruption](https://docs.wasmtime.dev/examples-interrupting-wasm.html) and [store limits](https://docs.wasmtime.dev/api/wasmtime/struct.StoreLimitsBuilder.html). Consider it for CPU-heavy tools or Component Model interoperability. Pulley still uses a compiler to produce its bytecode. Adding a compiler to every UI build is hard to justify for these short event handlers. [Feature trimming](https://docs.wasmtime.dev/examples-minimal.html) and precompilation can change the tradeoff. No Wasmtime binary or performance delta was measured here.

| Authoring route | Fit for this contract |
| --- | --- |
| [Rust](https://doc.rust-lang.org/rustc/platform-support/wasm32-unknown-unknown.html) | First SDK target. Use a fixed buffer for tiny screens or typed JSON for complex state. The standard library target can be import-free. |
| C11 | Smallest measured artifact. Keep the header, bounds checks and exact response tests. More manual memory and encoding work. |
| [AssemblyScript](https://www.assemblyscript.org/introduction.html) | A TypeScript-like language with static Wasm types. Port pure reducers explicitly and audit allocator, abort imports and string conversion. Existing React and npm code needs adaptation. |
| [QuickJS in Wasm](https://github.com/justjake/quickjs-emscripten) | Bundle transpiled JavaScript with an interpreter and a narrow adapter. Test startup, memory and fuel before promising compatibility. Node APIs and TSX hooks still need a host implementation. |
| [ComponentizeJS](https://github.com/bytecodealliance/ComponentizeJS) | Packages JavaScript and SpiderMonkey behind a WIT world. A component needs a different host or adapter. The embedded engine alone exceeds this PoC's module limit. |
| [TinyGo](https://tinygo.org/docs/guides/webassembly/wasm/) | Useful for Go authors. The browser target normally expects JS helpers. Require an import audit and measure runtime initialization, allocation and collection with a freestanding build. |

Start with explicit preview packages and the same conformance tests in both hosts. Generate typed bindings for the JSON subset next. Keep the existing TypeScript adapter installed until an opt-in port reproduces events, state, errors and capability decisions. Introduce mediated RPC only after defining per-method authorization, request IDs, cancellation and stale-response handling. Revisit a component runtime if real plugins need richer interfaces.
