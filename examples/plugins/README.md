# Plugin examples

Choose a pattern below, then follow the [authoring guide](../../docs/guides/writing-plugins.md) to install it on a test daemon or use it as a starting point.

Run install commands from the checkout root. Add `--host localhost:6778` before `plugin` if your test daemon listens on 6778. The `make porffor-plugin-error-check` target runs every example in the table.

To test one pattern, use `make porffor-plugin-examples-check PLUGIN_EXAMPLE=focus-timer` with its directory name. Use `external-repo-starter` for the subfolder template.

| Pattern | Adapter | Slots | Manager actions | Install from checkout root |
| --- | --- | --- | --- | --- |
| [Workspace checklist](workspace-checklist/) | hexu | Tools sidebar and main page, `/checklist` | `checklist.list`, `checklist.add`, `checklist.toggle` | `paseo plugin install "$PWD/examples/plugins/workspace-checklist"` |
| [Focus timer](focus-timer/) | Paseo | Composer dock, main page, typed settings | `timer.status`, `timer.start`, `timer.stop` | `paseo plugin install "$PWD/examples/plugins/focus-timer"` |
| [Build monitor](build-monitor/) | hexu | Live main page, filters, expandable logs | `builds.status`, `builds.retry` | `paseo plugin install "$PWD/examples/plugins/build-monitor"` |
| [Snippet vault](snippet-vault/) | Server only | Manager | `snippets.list`, `snippets.save` | `paseo plugin install "$PWD/examples/plugins/snippet-vault"` |
| [Shared bookmarks](dual-client-bookmarks/) | hexu + Paseo | Main page in both clients | `bookmarks.list`, `bookmarks.add`, `bookmarks.remove` | `paseo plugin install "$PWD/examples/plugins/dual-client-bookmarks"` |
| [External tool starter](external-repo-starter/hexu-plugin/README.md) | hexu | Tool status card | `tool.status`, `tool.refresh` | `paseo plugin install "$PWD/examples/plugins/external-repo-starter/hexu-plugin"` |
| [Notes](hexu-ui-notes/) · [Paseo](paseo-notes/) · [DSH](dsh-notes/) | Three separate ports | Main page, composer item where the adapter supports it | List and clear, plus add or settings depending on the port | `paseo plugin install "$PWD/examples/plugins/hexu-ui-notes"` (or either sibling) |

Checklist items, timer sessions, snippets, bookmarks, and the simulated build feed live in memory and reset on server reload. Timer duration settings persist on the daemon. The external starter checks the Git version on the daemon using fixed arguments.

For native UI and Manager actions, enable **Settings → Plugins → Run compiled plugins** in hexu on Linux. Choose **Compile** beside the plugin. The vault contributes actions without a page. The Paseo client can run the timer and bookmarks React Native entries on web and mobile. See the [plugin interface](../../docs/reference/plugin-interface.md) for adapter and Manager limits.
