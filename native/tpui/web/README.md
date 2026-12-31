# TPUI Web (Experimental)

> [!WARNING]
> **Experimental:** Early WebAssembly browser client for Paseo; excluded from default desktop builds/releases.

Compiles `egui`/`eframe` to `wasm32-unknown-unknown`, renders on `<canvas>` via opaque high-performance WebGL2 by default (automatic fallback, or explicit `?renderer=webgpu` override without fallback), connects via same-origin WebSocket.

## Prerequisites

Rust 1.98+ + `wasm32-unknown-unknown` (`rustup target add wasm32-unknown-unknown`), `wasm-bindgen` CLI matching [Cargo.lock](Cargo.lock), `bun` ([build.ts](build.ts)), optional `wasm-opt` (Binaryen).

## Build and run locally

Release bundle (`builds/tpui-web/`, repo root): `make tpui-web`. Local server + same-origin `/ws` proxy:
`bun native/tpui/web/build.ts --serve --daemon http://127.0.0.1:6767` → `http://127.0.0.1:4173/`. Default WS URL follows `window.location` (`ws://<host>/ws` on `http:`, `wss://<host>/ws` on `https:`). Query params: `?url=wss://host:port/ws` (override WS), `?renderer=webgpu` (WebGPU only, no fallback), `?renderer=webgl2` (WebGL2 only), `?theme=light|dark` (default Light), `?demo` ([demo](#demo), ignores `?url`).

## Demo

`?demo` runs serverless via [src/demo.rs](src/demo.rs) (no WS): 2 workspaces, 4 scripted agents (Markdown streaming, tool calls, permissions, **Stop**/message reactions; ignores typed text — first reply notes this), sample Explorer files/diffs. Reload resets; **Demo** (tab bar) or **Connect to server** (sidebar footer) connects live.

## Same-origin deployment

Serve `builds/tpui-web/` (`index.html`, `tpui_web.js`, `tpui_web_bg.wasm`) on `/ws` origin: reverse proxy (Caddy/nginx/Traefik) serves `.wasm` as `application/wasm` and proxies `/ws` upgrades. Behind Paseo's static handler without `application/wasm`, JS loader falls back to `ArrayBuffer` instantiation.

## Verification

Host tests (URL derivation, JSON framing, streaming, permissions, draft recovery on send failure and disconnect, demo, `egui` rendering): `make tpui-web-check` or `cargo test --manifest-path native/tpui/web/Cargo.toml --locked`.

## Current limitations

- Paseo JSON WS (`clientType: "browser"`) only; no binary `tp1`/`tp3`.
- Supports workspace/agent listing, timeline history/streaming, messaging+draft recovery, cancellation, permissions, agent creation; omits desktop features (terminals, local dictation, file explorer, plugin UI panels).
- Connection-dialog daemon passwords stay in tab memory only (never stored/logged).
