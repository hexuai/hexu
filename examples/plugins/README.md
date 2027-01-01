# Plugin examples

Choose a pattern below, then follow the [authoring guide](../../docs/guides/writing-plugins.md) to install it on a test daemon or use it as a starting point.

Run install commands from the hexu checkout root. The installed Paseo backend uses the compatibility command `hexud`. To install directly into a running test daemon on port 6778, use `hexud --host localhost:6778 plugin install <path>` (or `paseo --host localhost:6778 plugin install <path>` on upstream Paseo).

Follow [Verify both halves](../../docs/guides/writing-plugins.md#verify-both-halves) to run the full gallery. Append a directory name such as `focus-timer` to test one pattern. Use `external-repo-starter` for the subfolder template.

| Pattern | Adapter | Slots | Manager actions | Install from checkout root |
| --- | --- | --- | --- | --- |
| [Workspace checklist](workspace-checklist/) | hexu | Tools sidebar and main page, `/checklist` | `checklist.list`, `checklist.add`, `checklist.toggle` | `hexu plugin add "$PWD/examples/plugins/workspace-checklist" --enable` |
| [Focus timer](focus-timer/) | Paseo | Composer dock, main page, typed settings | `timer.status`, `timer.start`, `timer.stop` | `hexu plugin add "$PWD/examples/plugins/focus-timer" --enable` |
| [Build monitor](build-monitor/) | hexu | Live main page, filters, expandable logs | `builds.status`, `builds.retry` | `hexu plugin add "$PWD/examples/plugins/build-monitor" --enable` |
| [Snippet vault](snippet-vault/) | Server only | Manager | `snippets.list`, `snippets.save` | `hexu plugin add "$PWD/examples/plugins/snippet-vault" --enable` |
| [Shared bookmarks](dual-client-bookmarks/) | hexu + Paseo | Main page in both clients | `bookmarks.list`, `bookmarks.add`, `bookmarks.remove` | `hexu plugin add "$PWD/examples/plugins/dual-client-bookmarks" --enable` |
| [External tool starter](external-repo-starter/hexu-plugin/README.md) | hexu | Tool status card | `tool.status`, `tool.refresh` | `hexu plugin add "$PWD/examples/plugins/external-repo-starter/hexu-plugin" --enable` |
| [Notes](hexu-ui-notes/) · [Paseo](paseo-notes/) · [DSH](dsh-notes/) | Three separate ports | Main page, composer item where the adapter supports it | List and clear, plus add or settings depending on the port | `hexu plugin add "$PWD/examples/plugins/hexu-ui-notes" --enable` (or either sibling) |

Checklist items, timer sessions, snippets, bookmarks, and the simulated build feed live in memory and reset on server reload. Timer duration settings persist on the daemon. The external starter checks the Git version on the daemon using fixed arguments.

For native UI and Manager actions, enable **Settings → Plugins → Run compiled plugins** in hexu on Linux. Choose **Compile** beside the plugin. The vault contributes actions without a page. The Paseo client can run the timer and bookmarks React Native entries on web and mobile. See the [plugin interface](../../docs/reference/plugin-interface.md) for adapter and Manager limits.

## Standalone Wasm previews

Build a [Rust screen](wasm-ui-rust/README.md), a [C11 screen](wasm-ui-c/README.md) or [one Rust module for a screen and a tool](wasm-poc/README.md). These use the [experimental Wasm host](../../docs/research/wasm-plugin-poc.md) outside the installable gallery.
