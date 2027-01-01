# TPUI Web (Experimental)

> [!WARNING]
> **Experimental:** compiles desktop `native/tpui` to WebAssembly; excluded from default desktop builds and release packages.

Builds `native/tpui` (`--example tpui_web`) for `wasm32-unknown-unknown`, rendering `AppState`, `ui::render_app`, icons, widgets, and all themes onto an HTML `<canvas>` (opaque high-performance WebGL2 default; `?renderer=webgpu` override/fallback) connected over WebSocket to a Paseo server or an in-page `?demo` backend.

## Prerequisites

- Rust 1.98+ with `wasm32-unknown-unknown` (`rustup target add wasm32-unknown-unknown`).
- `wasm-bindgen` CLI matching [../Cargo.lock](../Cargo.lock).
- `bun` for [build.ts](build.ts).
- Optional: `wasm-opt` (Binaryen) to shrink `.wasm`.

## Build and run locally

From repo root, build `builds/tpui-web/`:

```sh
make tpui-web
```

Or build and serve with a same-origin `/ws` proxy:

```sh
bun native/tpui/web/build.ts --serve --daemon http://127.0.0.1:6767
```

Open `http://127.0.0.1:4173/`. Default WebSocket URL derives from `window.location` (`ws://<host>/ws` on `http:`, `wss://<host>/ws` on `https:`).

Query parameters:
- `?url=wss://host:port/ws`: override initial daemon WebSocket URL.
- `?renderer=webgpu`: require WebGPU (no WebGL2 fallback).
- `?renderer=webgl2`: force WebGL2 only.
- `?theme=<name>`: initial desktop theme (`light`, `dark`, `midnight`, `liquid-glass`, `vista-aero`, `win2k`, `winxp`, `macos9`, etc.; default `light`).
- `?demo`: run [demo](#demo) (ignores `?url`).

## Demo

`?demo` runs without a daemon: [../src/web/demo.rs](../src/web/demo.rs) drives `AppState` via `UiCommand`/`DaemonEvent` with sample workspaces, agents, conversations, permission prompts, Explorer files/diffs, and Workspace Board posts (no WebSocket; reload resets).

## Same-origin deployment

Serve `builds/tpui-web/` (`index.html`, `tpui_web.js`, `tpui_web_bg.wasm`) on the same origin as Paseo's `/ws`:
- Configure your reverse proxy (Caddy, nginx, Traefik) to serve `.wasm` as `application/wasm` and proxy `/ws` WebSocket upgrades to the daemon.
- Behind Paseo's static handler without `application/wasm`, the generated loader falls back to `ArrayBuffer` instantiation automatically.

## Verification

Run browser host unit tests (`url_util`, demo backend):

```sh
make tpui-web-check
# or: cargo test --manifest-path native/tpui/Cargo.toml --locked web::
```

## Current limitations

- Paseo JSON WebSocket only; binary TP1/TP3 framing and relay Noise tunnels are native-only.
- Desktop OS subsystems (local SQLite caches, PTY/Ghostty terminals, Chromium CDP browser, MicroVMs, native dictation/audio, compiled AOT plugins, self-updates) are stubbed.
- Browser daemon passwords stay in tab memory only (never persisted or logged).
