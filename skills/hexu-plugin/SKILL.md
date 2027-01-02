---
name: hexu-plugin
description: Build and manage trusted hexu and legacy Paseo-compatible plugins. Use when the user asks to create, edit, install, reload, enable, disable, remove, publish, or troubleshoot a plugin, or to add client/server contributions such as screens, panels, sidebar items, composer controls, settings screens, hooks, agent tools, MCP servers, providers, or plugin RPCs.
---

Always write the product name `hexu` in lowercase, even in headings and at the start of sentences.

Do the work yourself instead of sending the user to docs. Input: user request, conversation, and skill arguments.

Daemon plugin SDK lives here. CLI and delegation: **hexu**. Coordination: **hexu-board**. Manager ops: **hexu-manager**. Native rendering: **hexu-ui-plugin**.

`hexu-server` runs `index.server.ts`. `hexu-ui` compiles `index.client.tsx` or `index.hexu.tsx`. Widgets, Porffor, and text previews: **hexu-ui-plugin**.

## Read the contract first

- hexu checkout: `docs/reference/plugin-interface.md`, `docs/reference/plugin-summaries.md`, `docs/reference/paseo-compatibility.md` (plus `paseo/public-docs/plugins/` if present).
- Elsewhere: fetch <https://paseo.sh/llms.txt> and read its plugin reference pages.
- Offline: this skill and **hexu-ui-plugin**.

Use only supported SDK registrations. Never import daemon internals or `@getpaseo/plugin/client/host`.

## Client contributions (`index.client.tsx`)

Register on `client`. Each returns a cleanup function. `addHeaderButton` and `addComposerPill` return `{ update, remove }`.

- `addScreen`: full page via `openScreen({ screenId, params })`
- `addWorkspacePanel`, `addAgentPanel`, `addFilePanel`: tabs beside agents, terminals, files
- `addSidebarHeaderItem`, `addSidebarFooterItem`, `addSidebarView`: sidebar entries or replacement views
- `addWorkspaceRowBadgeItem`: badges beneath workspace titles
- `addCommandCenterItem`, `addAction`, `addKeybinding`: Command Center, named actions, shortcuts
- `addSlashCommand`: `/name args` composer commands
- `addMarkdownMatcher`, `addCodeBlockRenderer`: Markdown patterns, fenced block renderers
- `addHeaderButton`, `addComposerPillItem`, `addComposerPill`, `addComposerItem`, `addNewWorkspaceItem`, `addAttachmentSource`, `addChatFooterItem`: header and composer UI
- `addSettingsScreen`: **Settings -> Plugins**
- `addTheme`: light or dark theme under **Settings -> Appearance**
- `addTimelineTransformer`, `addTimelineRenderer`: plugin-owned timeline items

Imports: `@getpaseo/plugin` (`defineRpc`, `defineSubscription`, `defineSettings`); `@getpaseo/plugin/client` (`usePaseo`, `useRpc`, `useSubscription`, `useSettings`, `useWorkspace`, `useAgent`, `useComposer`); `@getpaseo/plugin/client/ui` (host UI).

`hexu-ui` stubs or omits some APIs. Check **hexu-ui-plugin**. Feature-guard optional registrations when also targeting legacy clients.

## Server contributions (`index.server.ts`)

Register on `server`:

- `handle(contract, handler)`: RPCs (`defineRpc`) and streams (`defineSubscription`)
- `addHook(name, handler)`: workspace, worktree, agent, permission, message, and access operations. Never deprecated `server.on` or `server.before`
- `registerSettings`: persist `defineSettings`
- `registerProvider`: coding agent provider. ACP: `runAcpProvider` from `@getpaseo/plugin/server/acp`
- `registerUsageSource`: quota and usage reports
- `registerWorktreeManager`: external worktree managers

Set `permissions` on every `defineRpc` and `defineSubscription` (e.g. `["workspace.read"]`, `["workspace.write"]`). Default is `["daemon.manage"]`. Handlers prefer `context.paseo` (caller permissions). Reserve `server.paseo` for background timers or privileged tasks.

## Create

Absolute path on the daemon machine:

```bash
paseo plugin init /absolute/path/to/my-plugin   # --server-only: no client UI
cd /absolute/path/to/my-plugin
bun install
```

- `paseo-plugin.json`: `id`, `requirements`, optional `managerActions`, `build`
- `index.client.tsx` + `client/`: cannot import `server/` or `node:`
- `index.server.ts` + `server/`: cannot import `client/`, React, or React Native
- `shared/`: Zod contracts and plain values for both

Each entry default-exports one `contribute` that returns a sync or async cleanup releasing timers, watchers, sockets, and subscriptions.

## Dual hexu and legacy compatibility

For both hexu (`hexu-server` / `hexu-ui`) and legacy Paseo (daemon plus web, desktop, iOS, Android):

- Prefer `paseo-plugin.json`. Both read it. Legacy Paseo ignores `hexu-plugin.json`. If both ship, keep them byte-for-byte consistent. Conflicts fail closed on discovery and installation.
- hexu client adapter precedence: WASM ABI v1 -> `index.hexu.tsx`/`.ts` -> legacy `index.tpui.tsx`/`.ts` -> `index.client.tsx`/`.ts`/`.jsx`/`.js` -> DSH `dsh.client` -> headless Manager bridge. Pick the smallest matching layout:
  - `index.client.tsx`: legacy apps and `hexu-ui` AOT. Default for dual compatibility.
  - `index.hexu.tsx` + `index.client.tsx`: share `index.server.ts` and `shared/`. `hexu-ui` loads `index.hexu.tsx` for native pages and actions. Legacy Paseo loads `index.client.tsx`.
  - DSH: `package.json` `dsh.client` + `exports["./client"]`. Server implements `dsh.fetch`, `dsh.settings.read`, `dsh.settings.mutate` with strict route and setting validation.
  - Headless: `index.server.ts` + `managerActions` with `"rpc": true`. hexu builds a Manager bridge. Legacy Paseo still serves RPCs, settings, and hooks.
  - WASM ABI v1 (`"wasm": { "abi": 1, "ui": "...", "server": "..." }`): import-free guests, relative `.wasm` paths (no `..`). `"wasm"` disables script fallback. `ui` and `server` select independently. Legacy Paseo does not run hexu WASM guests natively.
- Guard optional client registrations (e.g. `typeof client.addX === "function"`). Keep hexu-only keys (`managerSummary`, `managerActions`) additive so legacy Paseo ignores them.
- If a hexu-only capability (`workspaceBoard`, `pluginSubscriptions`, `loopbackHttp`) is absent, detect it or handle the error and return `unavailable`. Do not crash or fabricate zeroed data.

## Manifest and metadata

Verify before shipping or publishing:

- `id`: lowercase ASCII matching `^[a-z][a-z0-9-]*$`, at most 128 bytes. `paseo` is reserved. Keep stable; settings persist under `plugin-settings/<id>/`.
- `name` and one-sentence `description`: no secrets or raw error dumps.
- `requirements.paseo`: explicit minimum daemon range, plus app requirement for newer client slots or hooks.
- `media`: relative `png`, `jpg`/`jpeg`, `webp`, or `gif`. No symlinks, no `..`, non-empty `<= 12 MiB`, valid image headers, pixels `<= 8192x8192`, intact PNG end chunks.
- `managerSummary`: `{ "id": "<plugin-id>", "description": "<=240 chars>" }` plus read-only RPC `manager.summary` (input `{}`). Return matching `id`, `description`, `status: "ok" | "unavailable"` (`reason` when unavailable, never fabricate `0`), `dataAt` (ISO-8601 or `null`), compact non-secret `summary`, optional `warnings` (`<= 5`), under the `8 KiB` cap.
- `managerActions`: explicit `effect: "read" | "change"` (`"change"` for any mutation or triggered work), `title`, `description`, strict `input` (`{ "type": "object", "properties": { ... }, "additionalProperties": false }`). `"hidden": true` for internal, sign-in, or secret/binary RPCs. `"rpc": true` for headless server-only actions.
- Least-privilege `permissions` on every `defineRpc` and `defineSubscription`. Omitted permissions default to Owner-level `["daemon.manage"]`.

## Client UI

- React Native primitives (`View`, `Text`, `Pressable`, `ScrollView`, `TextInput`). No HTML, `className`, CSS strings, `onClick`, or DOM globals outside `client/web.ts` gated on `Platform.OS === "web"`.
- Colors from `theme.colors` (`foreground`, `foregroundMuted`, `surface0`, `surface1`, `accent`, `border`). Type from `theme.fontSize` with fallbacks (`theme.fontSize?.base ?? 14`).
- Narrow windows and phones: `layout.compact`.
- Cached state: `useWorkspace(id, selector)`, `useAgent(id, selector)`. Daemon ops: `usePaseo()`. Plugin RPCs only for external APIs, credentials, local files, and shell.
- Keep secrets on the server. Never log them.

## Trust and `pluginsEnabled`

Plugins are trusted and unsandboxed. Server code reaches daemon files, processes, credentials, and network. Client code runs inside the app. Never install a plugin the user has not authorized or source you have not reviewed.

Before installing or enabling:

1. Find the daemon home (`hexu status --json` or `paseo daemon status --json`). Read `<home>/config.json`.
2. Check root `pluginsEnabled` (missing means `false`).
3. If not `true`, stop, explain that plugins run unsandboxed on the daemon and in the app, and ask for explicit permission.
4. Only after the user agrees, set it to `true` there and run `paseo reload --json`. Restart the daemon only with explicit approval.

## Manage

```bash
# Local hexu management
hexu plugin discover /absolute/path/to/plugin
hexu plugin add /absolute/path/to/plugin
hexu plugin list --json
hexu plugin update <id>
hexu plugin remove <id>
hexu plugins sync

# Live daemon control (hexu-server and legacy Paseo)
paseo plugin install /absolute/path/to/plugin
paseo plugin ls
paseo plugin reload <id>
paseo plugin logs <id>
paseo plugin enable <id>
paseo plugin disable <id>
paseo plugin remove <id>
```

Develop in a folder you own, installed by path. Never edit managed `plugins/` storage (Git, npm, registry installs).

## Verify

1. Typecheck: `bun run typecheck` or `npm run typecheck`.
2. For `hexu-ui`, preview with **hexu-ui-plugin**'s `scripts/preview.ts`.
3. Install or `paseo plugin reload <id>`. Confirm `running` in `paseo plugin ls`.
4. Check `paseo plugin logs <id>` for errors.
5. Exercise the screen, command, slash command, RPC, or hook in wide and compact layouts and dark and light themes. Verify `manager.summary` and `managerActions` if declared.
