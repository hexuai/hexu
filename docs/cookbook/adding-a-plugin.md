# Recipe: Adding a plugin

Create a plugin with daemon RPCs, a native `hexu-ui` screen, typed settings, and Manager actions, then verify both halves end to end. For the full walkthrough and troubleshooting table, see [Write and ship a plugin](../guides/writing-plugins.md).

## 1. Scaffold a self-contained plugin folder

Copy [`examples/plugins/external-repo-starter/hexu-plugin/`](../../examples/plugins/external-repo-starter/hexu-plugin/) or start with this layout inside your tool repository:

```text
my-tool/
  hexu-plugin/
    hexu-plugin.json    # or paseo-plugin.json for upstream Paseo compatibility
    shared/contracts.ts # defineRpc / defineSettings Zod schemas
    index.server.ts     # server.handle(...) RPC handlers
    index.hexu.tsx      # native hexu/plugin UI (Tools page, slash command, actions)
```

- **Choose your client adapter:** Use `index.hexu.tsx` (`hexu/plugin`) for native `hexu-ui`, add `index.client.tsx` (`@getpaseo/plugin/client`) if you also target Paseo React Native web/mobile clients, or omit the client entry and declare `"rpc": true` under `managerActions` for a headless Manager plugin. See [plugin interface](../reference/plugin-interface.md#adapters).
- **Expose read-only summaries:** Add `managerSummary` in the manifest and implement RPC `manager.summary` following the [plugin summary contract](../reference/plugin-summaries.md).

## 2. Link and test on a local daemon

```sh
hexu plugin discover ./my-tool --json
hexu plugin add ./my-tool --plugin my-tool --link --enable
```

In `hexu-ui`, enable **Settings → Experimental → Compiled plugins**, click **Compile** on your plugin row, and verify your page or Manager action. After editing server code on a running test daemon, use the installed backend CLI. Its `hexud` compatibility alias supports `hexud plugin reload <id>` and `hexud plugin logs <id>`.

## 3. Validate compilation and contracts

From the [server checkout](https://github.com/maci0/hexu-server), prepare the compiler with `make porffor-deps` and `make porffor-compiler`. From the umbrella checkout, set `porffor_checkout` to the prepared compiler source directory.

```sh
porffor_checkout=/path/to/prepared/porffor

# Compile one native client entry to a shared library
export PORF_ENTRY="$porffor_checkout/runtime/index.js"
node ../hexu-server/scripts/build-porffor-plugin-so.mjs \
  examples/plugins/build-monitor/index.hexu.tsx /tmp/build-monitor.so

# Check plugin error isolation and Manager RPCs
node ../hexu-server/scripts/porffor-plugin-error-check.ts "$porffor_checkout"
```

See the [plugin examples gallery](../../examples/plugins/README.md) for runnable patterns across all adapters.
