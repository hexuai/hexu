# Recipe: Adding a plugin

Build and test a native screen, daemon RPCs, typed settings and Manager actions. See the [walkthrough and troubleshooting guide](../guides/writing-plugins.md).

## 1. Scaffold a self-contained plugin folder

Copy the [starter](../../examples/plugins/external-repo-starter/hexu-plugin/) into your tool repository or create this layout.

```text
my-tool/
  hexu-plugin/
    hexu-plugin.json    # or paseo-plugin.json for upstream Paseo compatibility
    shared/contracts.ts # defineRpc / defineSettings Zod schemas
    index.server.ts     # server.handle(...) RPC handlers
    index.hexu.tsx      # native hexu/plugin UI (Tools page, slash command, actions)
```

For [dual clients](../reference/plugin-interface.md#adapters), add `index.client.tsx` (`@getpaseo/plugin/client`). Headless plugins omit clients and set `"rpc": true` per `managerActions` entry. For read-only summaries, declare `managerSummary` and implement [`manager.summary`](../reference/plugin-summaries.md).

## 2. Link and test on a local daemon

Review the source before enabling. Set the manifest ID to `my-tool` for this example.

```sh
hexu plugin discover ./my-tool --json
hexu plugin add ./my-tool --plugin my-tool --link --enable
```

Start the test daemon with the new configuration. [Compile and verify](../guides/writing-plugins.md#install-your-first-plugin-in-five-minutes) your page or Manager action in `hexu-ui`. [Reload server edits and check logs](../guides/writing-plugins.md#verify-both-halves).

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
```

[Runnable examples by adapter](../../examples/plugins/README.md)
