---
name: tpui-plugin
description: Make the UI of a Paseo plugin work in tpui, the native TurboPaseo desktop client. Use to write, port, compile, preview or debug a plugin for tpui, when a plugin works in Paseo but is missing, empty or broken in tpui, or when tpui shows "Plugin error" or fails to compile a plugin.
---

tpui has no plugin format of its own. It compiles the client code of a Paseo plugin (`index.client.tsx`) with Porffor into a native library and draws the result with its own widgets. The daemon runs the server code (`index.server.ts`) as it does for every client.

Use the `paseo-plugin` skill for the project layout, server code, installation and publishing. This skill covers what differs in tpui. tpui replaces the Paseo SDK with a stand-in that covers only part of it, and most gaps give no error.

## Requirements

- Linux. Other systems cannot load compiled plugins.
- The Linux x64 release installed by `tp` includes precompiled client libraries. tpui checks the installed plugin files, ABI, platform and library checksum on load. A missing or incompatible library triggers a local build unless a matching local build is cached.
- The plugin is installed on a daemon whose plugin folder this computer can read, normally the local one.
- For local builds, a TurboPaseo checkout with `make porffor-compiler` run once and `paseo/node_modules` installed (for `esbuild`), plus `node` and a C compiler. tpui looks for `scripts/build-porffor-plugin-so.mjs` in the folders above its executable, the tree it was built from and the current folder. An installed release omits the script. Set `TPUI_PLUGIN_COMPILER` to the script in the checkout.

The script is the reference for everything below. If it and this skill disagree, follow the script. To see whether tpui has a name, search the script for `export function NAME` or `export const NAME`. For methods of `client`, read `createPluginContext`, and for `usePaseo()`, read `__createPaseoApi`.

## What tpui shows

| Registration | In tpui |
| --- | --- |
| `addScreen`, `addWorkspacePanel` | A page. The sidebar has one row per plugin under **Tools**, which has the title of its first screen and opens it. Buttons on the page switch between several screens, and the command palette lists them all. |
| `addSettingsScreen` | A page behind the gear of the plugin's page |
| `addSidebarFooterIcon` | A button beside the app's own at the foot of the sidebar, with its badge. `openPopover` works here. Icons that have no room are not shown. |
| `addSidebarHeaderItem`, `addSidebarFooterItem` | Only the icon and the number of the plugin's sidebar row. `onPress` is ignored, and without a screen there is no row. |
| `addComposerItem`, `addComposerPillItem` | A lone `Select` or `Combobox` goes into the message box. Everything else goes above it, where text breaks into one letter per line unless it is in a `ComposerPill` or a `Pressable`. `openPopover` works here. |
| `addChatFooterItem` | Above the message box, not in the chat, with the same limit on text |
| `addCommandCenterItem`, `addAction` | An entry in the command palette, without keys. An action needs `run`, and is listed itself only if no Command Center item names it. |
| `addSlashCommand` | A slash command |
| `addTheme` | A theme |
| `addWorkspaceRowBadgeItem`, `addAttachmentSource`, `addFilePanel`, `addHeaderButton`, `addComposerPill`, `addKeybinding`, `addTimelineTransformer`, `addTimelineRenderer` | Accepted, but nothing is shown and nothing happens |
| `addAgentPanel`, `addSidebarView`, `addMarkdownMatcher`, `addCodeBlockRenderer`, `addNewWorkspaceItem`, `onNotificationOpen`, `workspaceLayout`, `sidebarView`, `playAudio`, `i18n` | Missing. Calling one ends `contribute` and adds a "Plugin error" page. |

If all that the user wants is in the last two rows, say that tpui cannot show it before you write code.

## Write code for both clients

**Imports.** A named import that tpui lacks stops the build with `No matching export`. Among the missing:

- `/client`: `useAgents`, `useWorkspaces`, `useProject`, `useProjects`, `useTerminal`, `useTerminals`, `useComposers`, `useNewWorkspace`, `useTabState`, `useTranslation`, `useFileBytes`
- `/client/ui`: `AgentChat`, `ExternalLink`, `Loading`, `ProjectIcon`, `SettingsGroup`, `Shortcut`, `SidebarSeparator`, `StreamedText`
- `react`: `Suspense`, `lazy`, `use`, `createRef`, `StrictMode`
- `react-native`: `Alert`, `Appearance`, `AppState`, `SectionList`, `RefreshControl`, `KeyboardAvoidingView`, `useColorScheme`

Import the module as a namespace and check the value. The build then only warns:

```tsx
import * as ui from "@getpaseo/plugin/client/ui";

const chat = ui.AgentChat ? <ui.AgentChat agentId={id} /> : <Text>{title}</Text>;
```

**Registrations.** Register what tpui has first, and check the rest:

```tsx
client.addScreen({ id: "main", title: "Reviews", icon: "ListChecks", Component: Main });
if (typeof client.addAgentPanel === "function") client.addAgentPanel(panel);
```

**Navigation.** Commands get `args`, `agent`, `workspace`, `paseo`, `rpc`, `openScreen` and `toast`, but no `workspaceLayout`. Fall back to `openScreen({ screenId })`, which also takes the ID of a workspace panel or settings screen. `params` do not arrive. Components get no `navigation` and no `tab`.

**Paseo calls.** `usePaseo()` has `agents.list`, `agents.ref(id).reload`, `.archive` and `.send` with a text, `workspaces.list` and `.archive`, and `projects.list`. `providers.snapshot` is empty and `setMetadata` rejects. Any other call, such as `agents.ref(id).cancel`, is not a function. Do that work in a plugin RPC, because the server code has the whole SDK.

**Data from the server.** `useRpc`, `useQuery`, `useMutation`, `useSettings`, `useSubscription` and `client.subscribe` work. On a daemon without the `pluginSubscriptions` feature a subscription stays `connecting`, so poll with `refetchInterval` if such daemons matter. Binary events do not arrive. `fetch` rejects.

**IDs.** Without a selected workspace or agent, a component gets the made-up IDs `ws_1` and `ag_1`. `useWorkspace` and `useAgent` return `undefined` for them.

**zod** is a stub that checks nothing: `safeParse` always succeeds, `transform` does not run, and `z.coerce` is missing. Validate in the server code.

**Manager.** Every RPC, settings object and command is an action that the Manager can run, described by its zod input. The Manager confirms each one unless `managerActions` in `paseo-plugin.json` says that it only reads. See [Actions](../../../../docs/reference/plugin-interface.md#actions).

**Input.**

- Only `onPress`, `onChangeText`, `onValueChange`, `onSelect`, `onOpenChange` and `onLayout` (with the width) fire. There is no hover, focus, long press, submit key or drag.
- `onPress` gets no event, so `event.stopPropagation()` throws.
- `SettingsInput` shows `initialValue` again after each run. Pass the current draft as `initialValue`, or the typed text disappears.

**Look.**

- `theme` has only `colors`: `surface0` to `surface2`, `foreground`, `foregroundMuted`, `foregroundExtraMuted`, `accent`, `accentForeground`, `border`, `statusSuccess`, `statusWarning` and `statusDanger`. Give a fallback for everything else, such as `theme.fontSize?.base ?? 14`.
- Sizes are numbers. Percentages work only in `width` and `left`. `mergeStyleInto` in `scripts/plugin-host/elements.js` lists the styles that count, and the rest is ignored, among them `minWidth`, `maxHeight`, `transform` and shadows.
- Icons are the Lucide names in `resolve_icon` of `native/tpui/src/plugin_aot.rs`. An unknown name shows as blocks.
- `Image` draws nothing, `Markdown` is plain text, and `Animated` does not move.

**State.** A page that is closed soon stops running and loses its component state. `localStorage` and module variables last until tpui closes or the plugin is compiled again. Keep what matters in settings (`useSettings`) or on the server.

Do not give a plugin the ID of a page that tpui has built in, such as `paseo-subscriptions`, `paseo-alias`, `paseo-cleanup`, `paseo-yolo`, `better-paseo` or `nested-workspaces`. tpui then shows its own page.

## Preview without a window

`scripts/preview.ts` beside this file needs `bun` and `node`. It bundles the plugin as tpui does, prints each page and control as text, and takes steps. It skips Porffor, so it takes about a second. The plugin's client code runs in Bun: preview only code that you trust. It finds the compiler script as tpui does.

```bash
bun scripts/preview.ts /path/to/plugin
bun scripts/preview.ts /path/to/plugin '[{"type":"Grace"},{"press":"Greet"},{"answer":{"message":"Hello"},"to":"greeting.create"}]'
```

Lines with `->` are what the plugin asks of tpui, such as requests, toasts and opened pages. `--help` lists the steps. Fix each `No matching export`, `Plugin error`, `NOT SHOWN` and `Plugin action error` that concerns something the user needs.

## Show it in tpui

1. Run the plugin's typecheck, then `paseo plugin install /path/to/plugin` or `paseo plugin reload ID`. `paseo plugin ls` must show it as `running`.
2. Ask the user to turn on **Settings → Plugins → Run compiled plugins** in tpui, open the plugin's row and choose **Compile**.
3. After each change to client code, the user chooses **Recompile** there. For tpui, `paseo plugin reload` updates only the server code.

To write a UI for tpui alone, name it `index.tpui.tsx` and import `tpui/plugin`. `examples/plugins/` in the TurboPaseo checkout has one plugin for each SDK that tpui runs.

To check the native build without tpui, run the compiler script yourself. A small plugin takes about 10 seconds:

```bash
node scripts/build-porffor-plugin-so.mjs /path/to/plugin/index.client.tsx /path/to/output.so
```

| Symptom | Cause |
| --- | --- |
| No sidebar row | **Tools** is collapsed, the plugin has no screen, compiled plugins are off, or it is not compiled yet |
| "Plugin error" page | `contribute` threw, often because it called something that tpui lacks. What was registered before that still works. tpui may show only `TypeError`; the preview shows the whole message. |
| "Plugin error: ..." message | A render, an event handler or a promise failed and nothing in the plugin caught it. tpui shows the text and the plugin goes on. The same text shows again only after another click, input or command. |
| "could not draw this screen" | A component threw. Read the message in the preview. |
| Works in the preview, fails in tpui | Porffor compiled it differently. Find the expression with small variants of the plugin and write it another way. |
| Old UI after a change | Not recompiled |
| `build-porffor-plugin-so.mjs was not found` | An installed release without `TPUI_PLUGIN_COMPILER` |
| `Could not locate Porffor` | `make porffor-compiler` was not run in the checkout |

Also check the plugin in Paseo itself, since the same code runs there. Say which of the two clients you tested, and name each feature that tpui does not show.
