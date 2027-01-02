# Recipe: Adding a backend

Integrate an agent server at the boundary you need. The [architecture overview](https://github.com/hexuai/hexu-server/blob/main/docs/architecture.md#v10-transparent-forwarding) describes how the two Rust `Backend` traits fit together.

## 1. Choose the integration route

| Route | When to choose it |
| --- | --- |
| **Manage a process behind `hexu-server`** | Package and supervise another backend behind the existing listener. Keep the CLI, UI, and installer contracts unchanged by serving the existing client protocol. |
| **Connect directly using the Paseo protocol** | A separately managed server already implements the WebSocket contract used by `hexu-paseo`. Point `hexu-ui` to its endpoint and verify feature negotiation. |
| **Add a `hexu-ui` client adapter** | The server has its own wire protocol or local store. Add an address scheme and translate to typed UI operations and events. |

## 2. Add a managed process

1. Open a checkout of [`hexuai/hexu-server`](https://github.com/hexuai/hexu-server). Use `PaseoBackend` as the reference implementation of the server's `Backend` trait.
2. Implement backend startup on a private local endpoint. Keep executable resolution, endpoint selection, and backend-specific arguments in the implementation. Let the gateway own the client listener and supervise the child.
3. Register the implementation and add the executable and its dependencies to the server bundle. Keep the gateway release tag independent of the bundled backend version.
4. Verify client protocol negotiation and forwarding over the public listener with an isolated home and port. Exercise startup failure, concurrent connections, child exit, and signal handling. See [server development](https://github.com/hexuai/hexu-server/blob/main/docs/development.md) for build and test commands.

`PaseoBackend` is the managed implementation in 1.0. A new implementation adds a server-side integration while keeping the existing public contract.

## 3. Add a client adapter

1. Open [`hexuai/hexu-ui`](https://github.com/hexuai/hexu-ui) and create a module under `src/client/`. See the [scripted test adapter](https://github.com/hexuai/hexu-ui/blob/main/src/client/backend/tests.rs) for a minimal example.
2. Claim a dedicated URL scheme such as `mine://host:port`. The Paseo adapter owns `ws://`, `wss://`, and `relay://`.
3. Register the adapter in `BACKENDS` in [`src/client/backend.rs`](https://github.com/hexuai/hexu-ui/blob/main/src/client/backend.rs) before the catch-all Paseo entry.
4. Follow the [client backend contract](../reference/backends.md) for address redaction, connection events, capability flags, unsupported operations, and reconnect behavior.

From the `hexu-ui` repository root, run:

```sh
gust cargo test --locked -j 64 client::backend
```

A guard test fails if UI code outside `src/client/` builds a Paseo wire message directly.
