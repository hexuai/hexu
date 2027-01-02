# Recipe: Adding a plugin

Build and test a plugin that works across Hexu, upstream Paseo, DSH, headless, or experimental WASM hosts, with clean metadata, typed settings, Manager actions, and read-only summaries. See the [authoring guide and troubleshooting table](../guides/writing-plugins.md).

## 1. Scaffold a self-contained plugin folder

Copy the [starter](../../examples/plugins/external-repo-starter/hexu-plugin/) into your tool repository or create this layout:

```text
my-tool/
  hexu-plugin/
    paseo-plugin.json   # preferred for Hexu + upstream Paseo compatibility
    assets/
      screenshot.png    # verify every manifest `media` path exists on disk
    shared/contracts.ts # defineRpc / defineSubscription / defineSettings Zod schemas
    index.server.ts     # server.handle(...) RPC handlers using context.paseo
    index.hexu.tsx      # native hexu/plugin UI (Tools page, slash command, actions)
    index.client.tsx    # optional Paseo React Native UI for stock Paseo + Hexu
    client/web.ts       # optional browser-only helpers gated on Platform.OS === "web"
```

Choose your target pattern from the [adapter decision table](../guides/writing-plugins.md#choose-a-client-adapter):

- **Hexu + stock Paseo:** Ship `paseo-plugin.json` (stock Paseo ignores additive Hexu fields like `managerSummary`, `managerActions`, and `wasm`). Use `index.client.tsx` alone or pair `index.hexu.tsx` + `index.client.tsx` (dual-client) over one `index.server.ts` and `shared/contracts.ts`. If you ship both `hexu-plugin.json` and `paseo-plugin.json`, keep them identical or discovery fails closed.
- **DSH:** Declare `dsh.client` and `exports["./client"]` in `package.json` and answer the [DSH daemon RPCs](../reference/plugin-interface.md#dsh-plugins).
- **Headless:** Omit client entries and set `"rpc": true` with strict JSON Schema `input` (`"additionalProperties": false`) per `managerActions` entry.
- **WASM ABI v1 (experimental):** Declare `"wasm": { "abi": 1, "ui": "...", "server": "..." }` in `paseo-plugin.json` without `build` commands ([UI PoC](../research/wasm-plugin-poc.md), [Server PoC](../research/wasm-server-plugin-poc.md)).

Before testing, verify the [Plugin metadata quality checklist](../guides/writing-plugins.md#plugin-metadata-quality-checklist): valid `id` (`[a-z][a-z0-9-]*`, ≤128 bytes, not `paseo`), `requirements.paseo`, verified `media` paths, `managerSummary` + [`manager.summary`](../reference/plugin-summaries.md), explicit `effect` / `hidden` / `additionalProperties: false` in `managerActions`, explicit `permissions` on every `defineRpc` and `defineSubscription`, and `context.paseo` in request handlers (`server.paseo` only for daemon-lifecycle observers).

## 2. Link and test on a local daemon

Review the source before enabling. Set the manifest ID to `my-tool` for this example.

```sh
# Hexu discovery and linked local dev
hexu plugin discover ./my-tool --json
hexu plugin add ./my-tool --plugin my-tool --link --enable
hexu plugin reload my-tool

# Upstream Paseo or live running daemon verification (requires paseo-plugin.json)
paseo --host localhost:6778 plugin install "$PWD/my-tool/hexu-plugin"
paseo --host localhost:6778 plugin reload my-tool
```

Start the test daemon with the new configuration. [Compile and verify](../guides/writing-plugins.md#install-your-first-plugin-in-five-minutes) your page or Manager action in `hexu-ui`, and verify [cross-host compatibility](../guides/writing-plugins.md#cross-host-compatibility-rules) (`layout.compact`, light/dark themes, feature-guarded optional `client.*` APIs, `Platform.OS === "web"` isolation, and fail-closed checks when a Hexu server capability is absent on stock Paseo). [Reload server edits and check logs](../guides/writing-plugins.md#verify-both-halves).

## 3. Validate compilation and contracts

In [hexu-server](https://github.com/hexuai/hexu-server), run `make porffor-deps` then `make porffor-compiler`. From the umbrella checkout, use the prepared compiler source directory.

```sh
porffor_checkout=/path/to/prepared/porffor

# Compile one native client entry to a shared library
export PORF_ENTRY="$porffor_checkout/runtime/index.js"
node ../hexu-server/scripts/build-porffor-plugin-so.mjs \
  examples/plugins/build-monitor/index.hexu.tsx /tmp/build-monitor.so

# Check plugin error isolation and Manager RPCs
node ../hexu-server/scripts/porffor-plugin-error-check.ts "$porffor_checkout"

# Run the full Porffor AOT plugin gallery check
node scripts/porffor-plugin-examples-check.ts "$porffor_checkout"
```

See the [cross-host testing matrix](../guides/writing-plugins.md#cross-host-testing-matrix) and [runnable examples by adapter](../../examples/plugins/README.md).
