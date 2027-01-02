# Build Monitor

Live build dashboard example with status filters, expandable logs, semantic theme colors, and Manager actions backed by a self-contained simulated build feed.

| Field | Value |
| --- | --- |
| **Plugin ID** | `build-monitor` |
| **Adapter pattern** | Native Hexu (`index.hexu.tsx` + `index.server.ts`) |
| **Supported hosts** | **Hexu** (`hexu-ui` compiled native UI + `hexu-server` / `hexu-paseo` daemon); daemon RPCs also load on **upstream Paseo** (no stock Paseo UI) |
| **Manifest** | [paseo-plugin.json](paseo-plugin.json) (`requirements.paseo: ">=0.22.4"`) |
| **State** | In-memory demo build feed (resets on daemon reload) |

## Entry points & metadata

- [paseo-plugin.json](paseo-plugin.json): Declares plugin metadata (`id: "build-monitor"`, `requirements.paseo: ">=0.22.4"`). No manifest `managerActions` overrides are needed because the native client registers actions directly.
- [index.hexu.tsx](index.hexu.tsx): Registers the **Build Monitor** page (`builds`, icon `Activity`) using `hexu/plugin` primitives (`useTheme()`, 3-second polling, `All` / `Running` / `Passed` / `Failed` filter chips, expandable logs, and retry button).
- [index.server.ts](index.server.ts): Implements typed daemon RPCs (`builds.status`, `builds.refresh`, `builds.retry`) over an in-memory build feed where retrying a failed attempt transitions through `running` to `passed`.

### Manager actions (registered via `ui.action`)

| Action ID | Effect | Input | Purpose |
| --- | --- | --- | --- |
| `builds.status` | `read` | `{}` | Read the current build feed |
| `builds.retry` | `change` | `{ id: string }` (1–32 chars) | Retry the current failed build |

## Try it locally

From the `hexu` checkout root:

```bash
hexu plugin discover "$PWD/examples/plugins/build-monitor" --json
hexu plugin add "$PWD/examples/plugins/build-monitor" --link --enable
```

1. In `hexu-ui` (Linux), enable **Settings -> Experimental -> Compiled plugins** and select **Compile** beside `build-monitor`.
2. Open **Tools -> Build Monitor**, inspect the failed build log, and click **Retry build** to watch it transition from `running` to `passed`.
3. After server edits, run `hexu plugin reload build-monitor`; after UI edits, select **Recompile** in `hexu-ui`.

To install directly on a running test daemon on port `6778`:

```bash
hexu-server --host localhost:6778 plugin install "$PWD/examples/plugins/build-monitor"
```

## Related docs

- [Plugin examples](../README.md)
- [Write and ship a plugin](../../../docs/guides/writing-plugins.md)
- [Plugin interface reference](../../../docs/reference/plugin-interface.md)
