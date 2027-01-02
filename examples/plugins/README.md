# Plugin examples

Choose a pattern below, then follow the [authoring guide](../../docs/guides/writing-plugins.md) to install it on a test daemon or use it as a starting point.

Run install commands from the hexu checkout root. `hexu-server` also runs the CLI of its Paseo backend. To install directly into a running test daemon on port 6778, use `hexu-server --host localhost:6778 plugin install <path>` (or `paseo --host localhost:6778 plugin install <path>` on upstream Paseo).

Follow [Verify both halves](../../docs/guides/writing-plugins.md#verify-both-halves) to run the full gallery. Append a directory name such as `focus-timer` to test one pattern. Use `external-repo-starter` for the subfolder template.

## Adapter matrix (all 14 examples)

Every example includes a `paseo-plugin.json` manifest with a valid `requirements.paseo` semver range so it passes validation on both Hexu and upstream Paseo. Hexu-specific keys (`managerActions`, `managerSummary`, `wasm`) are top-level additive fields that upstream Paseo safely ignores.

### Installable script examples

| Pattern | Client adapter | Server entry | Slots / UI | Manager actions | Install from checkout root |
| --- | --- | --- | --- | --- | --- |
| [Workspace checklist](workspace-checklist/) | Hexu (`index.hexu.tsx`) | TypeScript (`index.server.ts`) | Tools sidebar and main page, `/checklist` | `checklist.list`, `checklist.add`, `checklist.toggle` | `hexu plugin add "$PWD/examples/plugins/workspace-checklist" --enable` |
| [Build monitor](build-monitor/) | Hexu (`index.hexu.tsx`) | TypeScript (`index.server.ts`) | Live main page, filters, expandable logs | `builds.status`, `builds.retry` | `hexu plugin add "$PWD/examples/plugins/build-monitor" --enable` |
| [External tool starter](external-repo-starter/hexu-plugin/README.md) | Hexu (`index.hexu.tsx`) | TypeScript (`index.server.ts`) | Tool status card | `tool.status`, `tool.refresh` | `hexu plugin add "$PWD/examples/plugins/external-repo-starter/hexu-plugin" --enable` |
| [Hexu Notes](hexu-ui-notes/) | Hexu (`index.hexu.tsx`) | TypeScript (`index.server.ts`) | Main page, composer chip | `notes.list`, `notes.add`, `notes.clear` | `hexu plugin add "$PWD/examples/plugins/hexu-ui-notes" --enable` |
| [Focus timer](focus-timer/) | Paseo (`index.client.tsx`) | TypeScript (`index.server.ts`) | Composer dock, main page, typed settings | `timer.status`, `timer.start`, `timer.stop` | `hexu plugin add "$PWD/examples/plugins/focus-timer" --enable` |
| [Paseo Notes](paseo-notes/) | Paseo (`index.client.tsx`) | TypeScript (`index.server.ts`) | Main page, composer pill | `notes.list`, `notes.add`, `notes.clear` | `hexu plugin add "$PWD/examples/plugins/paseo-notes" --enable` |
| [Shared bookmarks](dual-client-bookmarks/) | Dual-Client (`index.hexu.tsx` + `index.client.tsx`) | TypeScript (`index.server.ts`) | Native page in Hexu, React Native page in Paseo | `bookmarks.list`, `bookmarks.add`, `bookmarks.remove` | `hexu plugin add "$PWD/examples/plugins/dual-client-bookmarks" --enable` |
| [DSH Notes](dsh-notes/) | DSH (`package.json` `dsh.client` + `exports["./client"]` -> `lib/client.js`) | TypeScript (`index.server.ts` answering `dsh.*` RPCs) | Main page, composer item, settings | `notes.list`, `notes.add`, `notes.clear` | `hexu plugin add "$PWD/examples/plugins/dsh-notes" --enable` |
| [Snippet vault](snippet-vault/) | Headless (`ManagerBridge` via `managerActions` `rpc: true`) | TypeScript (`index.server.ts`) | Manager only (no UI page) | `snippets.list`, `snippets.save` | `hexu plugin add "$PWD/examples/plugins/snippet-vault" --enable` |

Checklist items, timer sessions, snippets, bookmarks, notes, and the simulated build feed live in memory and reset on server reload. Timer duration settings persist on the daemon. The external starter checks the Git version on the daemon using fixed arguments.

For native UI and Manager actions, enable **Settings -> Plugins -> Run compiled plugins** in hexu on Linux. Choose **Compile** beside the plugin. The snippet vault contributes actions without a page. Upstream Paseo clients can run the `index.client.tsx` entries in `focus-timer`, `paseo-notes`, and `dual-client-bookmarks` on web and mobile. See the [plugin interface](../../docs/reference/plugin-interface.md) for adapter and Manager limits.

### Standalone WASM ABI v1 examples

Declaring `"wasm": { "abi": 1, ... }` selects the WASM ABI v1 host and never falls through to script entries.

| Pattern | WASM roles (`wasm.abi: 1`) | Language | Host / preview |
| --- | --- | --- | --- |
| [Wasm Counter (Rust)](wasm-ui-rust/README.md) | `ui` (`ui.wasm`) | Rust (`no_std`) | [Experimental Wasm UI host](../../docs/research/wasm-plugin-poc.md) |
| [Wasm Counter (C)](wasm-ui-c/README.md) | `ui` (`ui.wasm`) | C11 (freestanding) | [Experimental Wasm UI host](../../docs/research/wasm-plugin-poc.md) |
| [Tally (Rust)](wasm-server-rust/README.md) | `server` (`server.wasm`) | Rust (`no_std`) | [Experimental Wasm server host](../../docs/research/wasm-server-plugin-poc.md) |
| [Tally (C)](wasm-server-c/README.md) | `server` (`server.wasm`) | C11 (freestanding) | [Experimental Wasm server host](../../docs/research/wasm-server-plugin-poc.md) |
| [Wasm Counter (Dual UI + Server)](wasm-poc/README.md) | `ui` + `server` (`wasm_counter.wasm`) | Rust (`no_std`) | Both UI preview and Node server harness (`counter.add`) |
