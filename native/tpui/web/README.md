# TPUI Web (Experimental)

> [!WARNING]
> **Experimental:** TPUI Web is an early WebAssembly browser client for Paseo. It is not part of the default desktop build or release packages.

TPUI Web compiles an `egui`/`eframe` workspace client to `wasm32-unknown-unknown`, renders on an HTML `<canvas>` using an opaque high-performance WebGL2 context by default (with `?renderer=webgpu` override and automatic fallback), and connects over WebSocket to a Paseo server on the same origin.

## Prerequisites

- Rust 1.98 or newer with the `wasm32-unknown-unknown` target installed (`rustup target add wasm32-unknown-unknown` when using rustup).
- `wasm-bindgen` CLI matching the `wasm-bindgen` version in [Cargo.lock](Cargo.lock).
- `bun` to run [build.ts](build.ts).
- Optional: `wasm-opt` (from Binaryen) to shrink the release `.wasm` bundle.

## Build and run locally

From the repository root, build the release bundle into `builds/tpui-web/`:

```sh
make tpui-web
```

Or invoke the Bun script directly to build and serve locally with a same-origin `/ws` proxy to a Paseo server:

```sh
bun native/tpui/web/build.ts --serve --daemon http://127.0.0.1:6767
```

Open `http://127.0.0.1:4173/` in a browser. By default TPUI Web derives the daemon WebSocket URL from `window.location` (`ws://<host>/ws` on `http:`, `wss://<host>/ws` on `https:`).

Query parameters:

- `?url=wss://host:port/ws` overrides the initial daemon WebSocket URL.
- `?renderer=webgpu` requires WebGPU without falling back to WebGL2.
- `?renderer=webgl2` skips WebGPU fallback and runs on WebGL2 only.
- `?theme=light|dark` sets the initial theme (defaults to Light).
- `?demo` starts the [demo](#demo) and ignores `?url`.

## Demo

`?demo` runs the client without a Paseo server. [src/demo.rs](src/demo.rs) answers the client's frames inside the page with two sample workspaces, four agents, and sample workspace files and diffs for the right-side Explorer panel, and no WebSocket is opened. The agents follow fixed scripts: they stream Markdown replies, call tools, ask for permission, and react to **Stop** and to new messages. They don't read what the visitor types, and the first reply says so. Reloading the page starts the demo again.

Click **Demo** in the top tab bar or **Connect to server** in the sidebar footer to switch to a live Paseo daemon.

## Same-origin deployment

Serve the files in `builds/tpui-web/` (`index.html`, `tpui_web.js`, `tpui_web_bg.wasm`) on the same origin as the Paseo server's `/ws` endpoint:

- Configure your reverse proxy (Caddy, nginx, or Traefik) to serve `builds/tpui-web/` with `application/wasm` for `.wasm` files and proxy `/ws` WebSocket upgrades to the Paseo daemon.
- If served directly behind Paseo's static handler without an `application/wasm` MIME rule, the generated JS loader falls back to `ArrayBuffer` instantiation automatically.

## Verification

Run host unit tests (URL derivation, Paseo JSON protocol framing, timeline streaming, permission state, draft preservation on send failure/disconnect, the demo, and `egui` frame rendering):

```sh
make tpui-web-check
```

Or directly:

```sh
cargo test --manifest-path native/tpui/web/Cargo.toml --locked
```

## Current limitations

- Speaks Paseo's JSON WebSocket protocol (`clientType: "browser"`); binary Turbopaseo (`tp1`/`tp3`) framing is not enabled yet.
- Covers core workspace and agent flows (workspace/agent listing, timeline history and live streaming, messaging with draft recovery, turn cancellation, permission responses, and creating new agents). Desktop-only features such as embedded terminals, local dictation, file explorer, and plugin UI panels are not included.
- Daemon passwords entered in the Connection dialog stay in memory for the current browser tab only and are never written to storage or logged.
