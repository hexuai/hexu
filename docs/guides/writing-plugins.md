# Write and ship a plugin

Build a daemon RPC and UI surface, add typed settings, expose Manager actions and summaries, and ship a package that works cleanly across Hexu, upstream Paseo, DSH, headless, or experimental WASM hosts. [Runnable examples](../../examples/plugins/README.md)

## Install your first plugin in five minutes

Use a local test daemon and `hexu` CLI (`paseo` for upstream Paseo). Native preview requires Linux, hexu, [prepared Porffor toolchain](#verify-both-halves), Node.js, C compiler and esbuild. The starter checks Git on the daemon’s PATH.

1. Review the [starter](../../examples/plugins/external-repo-starter/hexu-plugin/). From the checkout root, copy and install it.

   ```bash
   plugin_dir="$(mktemp -d)/hexu-plugin"
   cp -R examples/plugins/external-repo-starter/hexu-plugin "$plugin_dir"
   hexu plugin add "$plugin_dir" --enable
   hexu plugin list
   ```

   Start the test daemon with the updated configuration. For live installation on a remote or custom daemon, use the backend CLI through `hexu-server` instead of the two `hexu` commands. For example, with the Paseo backend run `hexu-server --host localhost:6778 plugin install "$plugin_dir"` then `hexu-server --host localhost:6778 plugin ls`. Verify `external-repo-starter` is running.

2. If hexu cannot locate the checkout, set `HEXU_UI_PLUGIN_COMPILER` to the absolute path of `../hexu-server/scripts/build-porffor-plugin-so.mjs`. Connect to that daemon. Enable **Settings → Experimental → Compiled plugins** and select **Compile** on the plugin row.
3. **Tools → Tool Status → Check again** shows the daemon’s Git version or explains its absence. Edit the installed [client heading](../../examples/plugins/external-repo-starter/hexu-plugin/index.hexu.tsx) and **Recompile** to verify.

## Choose a client adapter

Clients handle input and navigation. Daemons validate inputs, manage data, enforce permissions and execute tools. See [entry priority and SDKs](../reference/plugin-interface.md#adapters) and [Hexu and the Paseo backend](../reference/paseo-compatibility.md#plugins-cli-and-storage).

| Pattern | Entrypoints | Target hosts | Manager integration | Example |
| --- | --- | --- | --- | --- |
| **Native Hexu** | `index.hexu.tsx` (`hexu/plugin`) + `index.server.ts` | `hexu-ui` desktop (compiled AOT) + `hexu-server` / `hexu-paseo` | Direct `ui.action` + optional `managerSummary` | [Workspace Checklist](../../examples/plugins/workspace-checklist/index.hexu.tsx), [Build Monitor](../../examples/plugins/build-monitor/index.hexu.tsx) |
| **Paseo React Native** | `index.client.tsx` (`@getpaseo/plugin/client`) + `index.server.ts` | Stock Paseo desktop, mobile, and web **and** `hexu-ui` (compiled via Paseo adapter) | Imported `defineRpc` / `defineSettings` / commands refined by `managerActions` | [Focus Timer](../../examples/plugins/focus-timer/index.client.tsx) |
| **Dual-Client** | `index.hexu.tsx` + `index.client.tsx` sharing `index.server.ts` and `shared/contracts.ts` | `hexu-ui` prefers `index.hexu.tsx`; stock Paseo desktop, mobile, and web load `index.client.tsx` | Native `ui.action` in `hexu-ui` + `managerActions` / `managerSummary` | [Shared Bookmarks](../../examples/plugins/dual-client-bookmarks/) |
| **DSH** | `package.json` (`dsh.client` + `exports["./client"]`) + `index.server.ts` | `hexu-ui` DSH adapter (browser half paired with daemon RPCs `dsh.fetch`, `dsh.settings.read`, `dsh.settings.mutate`) | Settings + `managerActions` `"route"` entries | [DSH Notes](../../examples/plugins/dsh-notes/) ([contract](../reference/plugin-interface.md#dsh-plugins)) |
| **Headless (server-only)** | `index.server.ts` (no client entry) | Any compatible Hexu or Paseo daemon; `hexu-ui` compiles a Manager bridge for opted-in RPCs | `managerActions` with `"rpc": true` + `managerSummary` (`manager.summary`) | [Snippet Vault](../../examples/plugins/snippet-vault/) |
| **WASM ABI v1 (experimental)** | Manifest `wasm.ui` and/or `wasm.server` (`"wasm": { "abi": 1, ... }`) | `hexu-ui` opt-in Wasmi preview (`wasm.ui`) and Node/Bun `hexu-paseo` WASM server host (`wasm.server`); not supported by stock Paseo | `hexu.manifest` tool/RPC discovery + `managerActions` `"rpc": true` fallback | [Shared Rust + tool](../../examples/plugins/wasm-poc/README.md), [UI](../../examples/plugins/wasm-ui-rust/README.md), [Server](../../examples/plugins/wasm-server-rust/README.md) ([UI PoC](../research/wasm-plugin-poc.md), [Server PoC](../research/wasm-server-plugin-poc.md)) |

Pick **Paseo React Native** (`index.client.tsx`) when one cross-platform UI covers both stock Paseo (web, desktop, mobile) and Hexu. Pick **Dual-Client** when you want a tailored native `hexu/plugin` desktop UI without dropping stock Paseo support. Pick **Headless** when only daemon RPCs, agent tools, Manager actions, or `manager.summary` are needed.

## Define the manifest, RPC, and UI

1. **Choose the manifest filename.** Place [`paseo-plugin.json` or `hexu-plugin.json`](external-plugins.md#repository-layout) beside your entrypoints.
   - **Prefer `paseo-plugin.json` whenever your plugin targets both stock Paseo and Hexu.** Stock Paseo ignores additive Hexu fields (`managerSummary`, `managerActions`, `wasm`), while both `paseo plugin install` and `hexu plugin add` load it directly.
   - Use `hexu-plugin.json` only for Hexu-exclusive packages; `hexu plugin add` generates a Paseo-compatible manifest for the managed backend on install, whereas stock `paseo plugin install` requires `paseo-plugin.json`.
   - **Never let dual manifests drift.** If you ship both `hexu-plugin.json` and `paseo-plugin.json`, they MUST agree identically or plugin discovery fails closed.
2. **Define typed contracts and explicit permissions.** Define [contracts](../../examples/plugins/dual-client-bookmarks/shared/contracts.ts) with `defineRpc` and `defineSubscription` plus Zod schemas. Declare explicit `permissions` (for example `"workspace.read"`, `["workspace.read", "daemon.manage"]`, or `["daemon.manage"]`) on every RPC and subscription ([Approval Advisor contracts](../../plugins/approval-advisor/shared/contracts.ts)). Omitting `permissions` defaults to Owner-only `daemon.manage`, which blocks non-owner collaborators from read-only or workspace-scoped screens.
3. **Separate caller-scoped and daemon-scoped APIs.** Register [handlers](../../examples/plugins/dual-client-bookmarks/index.server.ts) via `server.handle` in `index.server.ts`’s default export.
   - Use **`context.paseo`** inside RPC, subscription, and tool handlers so every resource access runs with the invoking caller’s permissions.
   - Reserve **`server.paseo`** strictly for daemon-lifecycle background watchers or event observers set up during `contribute(server)`, and tear them down in the cleanup function returned on unload.
4. **Register UI cleanly.** Check [SDK types](https://github.com/hexuai/hexu-server/blob/main/scripts/plugin-host/hexu.d.ts) and [slot support](https://github.com/hexuai/hexu-ui/blob/main/skills/hexu-ui-plugin/SKILL.md#what-hexu-ui-shows). Register UI in the client default export. Use `page` for Tools, `action` with `slash` for commands, and [semantic `useTheme()` colors plus visible status text](../../examples/plugins/build-monitor/index.hexu.tsx). Paseo clients need phone-sized layouts, React Native controls and `theme.colors`.

Share contracts and plain data in `shared/`. Isolate platform or runtime dependencies in entrypoints or `client/` and `server/`. Clean up timers and subscriptions. Persist across reloads via settings or daemon-side `dataDir`.

## Plugin metadata quality checklist

Before publishing or linking a plugin, verify every metadata and contract field:

- **`id`:** Matches `[a-z][a-z0-9-]*`, at most 128 bytes, stable across releases, and not the reserved ID `paseo`.
- **`name`:** Short, clear display name (mark experimental plugins explicitly, e.g. `Name (Experimental)`).
- **`description`:** Concise, accurate summary of what the plugin does, noting any experimental status or sensitive data scope.
- **`requirements.paseo`:** Explicit minimum daemon version matching the SDK features and permissions you call (for example `">=0.22.4"`, `">=0.23.0"`, or `">=0.23.2"`).
- **`media`:** Relative screenshot paths (such as `["assets/screenshot-overview.png"]`) whose files actually exist on disk inside the plugin folder with no symlinks or broken paths.
- **`managerSummary` + `manager.summary` RPC:** Declare `"managerSummary": { "id": "<plugin-id>", "description": "..." }` in the manifest and register read-only RPC `manager.summary` conforming to the [summary contract](../reference/plugin-summaries.md) (`version: 1`, matching `id`, `description`, `status: "ok" | "unavailable"`, `dataAt`, sanitized `summary`, and `reason` instead of fabricated zeroes when unavailable).
- **`managerActions`:** Declare explicit `effect: "read"` or `"change"` (mutations or triggered work), `title`, `description`, and an object-shaped JSON Schema `input` with `"additionalProperties": false`. Set `"rpc": true` for server-only/headless or WASM fallback actions, and set `"hidden": true` on internal, raw-control, image-returning, or secret-bearing RPCs.
- **`permissions` on every RPC and subscription:** Set explicit `permissions` on every `defineRpc` and `defineSubscription` contract so collaborators are not blocked by the default `daemon.manage`, while keeping host-admin operations explicitly gated on `daemon.manage`.
- **`context.paseo` vs `server.paseo`:** Every request handler uses `context.paseo`; `server.paseo` is used only for daemon-scoped background observers and never to bypass caller authorization.

## Cross-host compatibility rules

Follow these rules so one codebase runs reliably across Hexu desktop, stock Paseo (web, desktop, iOS, Android), and older daemon builds:

- **Feature-guard optional client APIs:** Before registering host-specific surfaces, check that the method exists on `client` (for example `typeof client.workspaceLayout === "function" && typeof client.addComposerPillItem === "function"`, as in [Sortie’s client entry](../../plugins/sortie/index.client.tsx)). Always keep a core screen and sidebar entry that work without optional extensions.
- **Support `layout.compact` and light/dark themes:** Read `layout.compact` on Paseo surfaces so headers, rows, and action bars adapt cleanly to mobile screens and narrow sidebars. Never hardcode light or dark colors: use semantic `theme.colors` (Paseo) or `useTheme()` (native Hexu) paired with visible status labels.
- **Isolate DOM and browser APIs in `client/web.ts`:** Keep every browser-only call (`window`, `document`, focus/ARIA helpers, `window.open`) inside a dedicated `client/web.ts` module gated on `Platform.OS === "web"` (and `typeof window !== "undefined"`), returning `null` or no-ops on mobile and in `hexu-ui`’s native client (which has no DOM refs). See [Sortie’s web helper](../../plugins/sortie/client/web.ts).
- **Fail closed when required server capabilities are missing:** When a server handler depends on a Hexu-only daemon capability or API that stock Paseo does not provide, detect its absence explicitly and fail closed with a clear error (or `status: "unavailable"` with a `reason` in `manager.summary`). Never silently downgrade security/capability checks or return fabricated success data on stock Paseo.

## Add typed settings

- [Schema](../../examples/plugins/focus-timer/shared/contracts.ts) · Version with `defineSettings`. Focus Timer bounds host-scoped durations and supplies defaults.
- [Server](../../examples/plugins/focus-timer/index.server.ts) · Call `server.registerSettings` and read current preferences each session start. Always validate server-side, even with form checks. AOT uses a Zod shim.
- [Form](../../examples/plugins/focus-timer/index.client.tsx) · Load values and display drafts via `useSettings`. Save against the revision at edit start. On conflicting saves, show the error and offer reload.

## Expose actions to Manager

Separate `effect: "read"` from `effect: "change"` (mutations or triggered work require confirmation). [Build Monitor](../../examples/plugins/build-monitor/index.hexu.tsx) separates status from retry.

- Native · Register `ui.action` with ID, title, object-shaped JSON Schema input and handler (usually calls an RPC).
- Paseo · Describe, classify or hide imported RPCs by ID in [`managerActions`](../../examples/plugins/focus-timer/paseo-plugin.json).
- Headless · [Opt in](../../examples/plugins/snippet-vault/paseo-plugin.json) with `"rpc": true` per RPC. Match keys to RPC names. Supply `title`, `description`, `effect` and object-shaped JSON Schema `input` with `"additionalProperties": false`. hexu compiles a bridge for discovery and execution.

Validate untrusted inputs server-side. Return compact structured results without credentials, private content, raw environment variables or subprocess errors. [Snippet Vault](../../examples/plugins/snippet-vault/index.server.ts) lists names and lengths, leaving content RPC unlisted. Check [confirmation, output and client limits](../reference/plugin-interface.md#safety-and-limits).

### Expose read-only summaries

Unlike `managerActions` (which require a connected `hexu-ui` window with compiled plugins enabled), [read-only summaries](../reference/plugin-summaries.md) work headlessly on the daemon via `manager_plugin_summaries`. Declare `managerSummary` in `paseo-plugin.json`, implement the read-only `manager.summary` RPC returning the v1 envelope (`<= 8,192` UTF-8 bytes, sanitized, no secrets or prompts), and return `status: "unavailable"` with a concise `reason` whenever backing state cannot be read.

## Ship the plugin in a tool repository

Copy the [starter](../../examples/plugins/external-repo-starter/hexu-plugin/README.md) alongside tool sources (e.g. `gust/hexu-plugin/`) with `paseo-plugin.json` (recommended for Hexu + upstream Paseo compatibility), server, client entry (if not headless), verified `media` assets, and README. Probe your tool using fixed commands or validated arguments. Set a short timeout. Return only required UI or Manager fields.

[Install from a subfolder](external-plugins.md). The daemon loads its manifest.

- Local development · `hexu plugin add "$PWD/hexu-plugin" --link --enable`
- Managed Git · `hexu plugin add 'owner/tool?path=hexu-plugin#v1.0.0'`
- Running daemon · `hexu-server plugin install github:owner/tool:hexu-plugin --ref v1.0.0` (or `paseo plugin install` on upstream Paseo)

## Verify both halves

On Linux with Node.js 24+ and a C compiler, [prepare Porffor and check isolation](../cookbook/adding-a-plugin.md#3-validate-compilation-and-contracts). From the umbrella checkout, reuse that compiler with sibling `hexu-server` and `hexu-paseo` repositories (overrides `HEXU_SERVER_REPO_DIR` and `HEXU_PASEO_DIR`).

```sh
node scripts/porffor-plugin-examples-check.ts "$porffor_checkout"
```

The [gallery check](../../scripts/porffor-plugin-examples-check.ts) compiles every client (both bookmark entries and headless bridge included), loads each library and exchanges UI events and RPC answers with handlers. Add scenarios for new examples.

### Automated pre-PR validation

Before opening a pull request or running full Porffor AOT compilation, run the zero-dependency Node.js validators from the `hexu/` checkout root to verify manifests and ecosystem integrity locally in under 200 ms:

```sh
# Verify all 23 umbrella first-party and example plugins, README links, media assets, and SHA-256 skill parity
node scripts/check-plugin-ecosystem.mjs

# Run the multi-repo ecosystem health runner across hexu, hexu-paseo, hexu-plugins, and hexu-core
node scripts/check-ecosystem-health.mjs
```

- [`scripts/check-plugin-ecosystem.mjs`](../../scripts/check-plugin-ecosystem.mjs): verifies manifest schemas, dual-manifest parity, media assets, README relative links, and SHA-256 sibling skill parity across all 23 umbrella first-party (`plugins/*`) and example (`examples/plugins/*`) plugins. Supports `--self-test`, `--json`, and `--skip-sibling-skills`.
- [`scripts/check-ecosystem-health.mjs`](../../scripts/check-ecosystem-health.mjs): runs cross-repo plugin, skill-parity, community registry, core docs, and manifest checks across `hexu`, `hexu-paseo`, `hexu-plugins`, and `hexu-core` with pass/skip/fail and duration reporting (sibling repositories that are not checked out are skipped cleanly). Supports `--list`, `--json`, `--self-tests`, `--full-manifests`, `--only <csv>`, `--skip <csv>`, and `--fail-fast`.

### Cross-host testing matrix

Verify every target host your plugin claims to support before releasing:

| Target / Check | Command or action | What it verifies |
| --- | --- | --- |
| **Manifest & discovery** | `hexu plugin discover <path> --json` | Valid `id` grammar, single manifest or identical `hexu-plugin.json` / `paseo-plugin.json`, adapter detection, fingerprint, no symlinks (runs no plugin code) |
| **Hexu local linked dev** | `hexu plugin add <path> --link --enable` then `hexu plugin reload <id>` | Daemon startup, RPC/subscription registration, `manager.summary`, hot reload on server edits, logs via `hexu-server plugin logs <id>` |
| **Upstream Paseo / live daemon** | `paseo plugin install <path>` then `paseo plugin reload <id>` (add `--host <endpoint>` for remote/test daemons) | `paseo-plugin.json` compatibility on stock Paseo, React Native `index.client.tsx` on web/desktop/mobile, `layout.compact`, dark/light themes, fail-closed capability checks |
| **Porffor AOT compilation** | `node scripts/porffor-plugin-examples-check.ts "$porffor_checkout"` (or `build-porffor-plugin-so.mjs` + `porffor-plugin-error-check.ts`) | Native `index.hexu.tsx`, Paseo `index.client.tsx`, DSH, or headless bridge compiles to `.so`, renders UI trees, exchanges RPCs, and isolates errors |
| **WASM ABI v1 (if used)** | Build `wasm32-unknown-unknown` guest; run `hexu-ui` `--features wasm-plugins` tests and/or install `wasm.server` on a test daemon | Valid `wasm.abi: 1` manifest, ≤512 KiB module, `hexu.manifest` discovery, bounded memory/fuel/KV limits ([UI](../research/wasm-plugin-poc.md), [Server](../research/wasm-server-plugin-poc.md)) |

Test valid and invalid daemon requests, collaborator vs owner permissions, Manager `describe` schemas, reads, confirmed changes, `manager.summary` (ok and unavailable paths), empty data, failures and recovery as in the build dashboard scenario.

- Server edits · `hexu plugin reload <id>` on the test daemon (`paseo plugin reload <id>` on upstream Paseo; `hexu-server plugin reload <id>` on older CLIs). For startup or RPC failures, run `hexu-server plugin logs <id>`.
- Native edits · Recompile in hexu.
- React Native (`index.client.tsx`) · Reload and test narrow windows (`layout.compact`), dark/light themes, and web vs non-web paths (`client/web.ts`).

| Symptom | Check |
| --- | --- |
| Discovery fails on dual manifests | `hexu-plugin.json` and `paseo-plugin.json` must match identically (or keep only `paseo-plugin.json`) |
| Collaborator gets permission denied | Add explicit `permissions` (e.g. `"workspace.read"`) on `defineRpc` / `defineSubscription` instead of relying on default `daemon.manage` |
| Crash on stock Paseo or mobile | Feature-guard optional `client.*` APIs and move DOM access into `client/web.ts` gated on `Platform.OS === "web"` |
| Missing Tools row | Connected daemon running plugin, compiled plugins enabled, page registered |
| Missing AOT export | Adapter imports and supported primitives |
| Missing Porffor/esbuild | Pinned compiler and dependencies in `HEXU_PASEO_DIR` (default `../hexu-paseo`) |
| RPC/save failure | Logs and input/output schemas. Reload stale settings before retrying. |
| Missing Manager action | Library advertisement, manifest visibility (`hidden`), `additionalProperties: false` schema, and recompilation |
