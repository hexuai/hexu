# Plugin read-only summary contract

Defines how daemon plugins expose compact, secret-free, headless read-only summaries to Manager via `manager_plugin_summaries` (`manager.plugins.summaries`).

## Declaring a summary

Add optional `managerSummary` in `paseo-plugin.json` (and identical `hexu-plugin.json` if both files are present; see [Dual-compatible manifest specification](plugin-interface.md#dual-compatible-manifest-specification)). Stock Paseo daemons safely strip unknown top-level manifest keys, so declaring `managerSummary` preserves two-way compatibility:

```json
{
  "id": "example-plugin",
  "managerSummary": {
    "id": "example-plugin",
    "description": "Short summary of what this plugin reports."
  }
}
```

Manifest metadata rules:
- `managerSummary.id` (required, trimmed string, `1..120` chars): MUST match the plugin's canonical manifest `id` (and the `id` returned by `manager.summary`). Manager discovers manifest declarations from `<pluginDir>/paseo-plugin.json` and canonicalizes legacy `paseo-*` plugin IDs (`paseo-alias`, `paseo-cleanup`, `paseo-daybreak`, `paseo-manager`, `paseo-parquet`, `paseo-subscriptions`, `paseo-visual-ask`, `paseo-yolo`) to their bare IDs.
- `managerSummary.description` (required, trimmed string, `1..240` chars): plain-text summary of what the plugin reports (no ANSI/control characters or secrets). Keep it consistent with the `description` returned by `manager.summary`.

Register read-only daemon RPC `manager.summary` (input `{}` via `z.object({}).default({})`, with explicit least-privilege read-only `permissions` such as `["daemon.manage"]` or `["workspace.read", "daemon.manage"]`). The handler MUST be strictly read-only, headless (no `hexu-ui` dependency), and idle-safe (no background polling timers), returning:
- `version` (`1`, optional): contract version (`1`).
- `id` (`string`, trimmed `1..120` chars): MUST match the plugin's canonical ID (any mismatch fails closed as `status: "unavailable"` with reason `"manager.summary id mismatch."`).
- `description` (`string`, trimmed `1..500` chars on wire, sanitized and capped to `<= 240` chars): concise label consistent with manifest `managerSummary.description`.
- `status` (`"ok" | "unavailable"`): MUST return `"unavailable"` when backing state, an optional Hexu-only daemon API, or an external tool is unreadable — never fabricate `0`, `false`, or empty counts.
- `dataAt` (`string | null`): ISO-8601 observation timestamp (normalized to UTC ISO-8601) or `null` when unavailable/unobserved.
- `summary` (`object`, optional): compact structured counts, booleans, enums, and small bounded preview rows only. Construct allowlisted non-secret payloads at the source — never include credentials, tokens, prompts, transcripts, raw message/email bodies, raw CLI arguments/stderr, or custom host filesystem/socket paths.
- `warnings` (`string[]`, optional): at most `5` short sanitized warning strings (each capped at `200` chars).
- `reason` (`string`, optional): required when `status` is `"unavailable"` (short static or sanitized explanation `<= 240` chars; never raw stack traces or stderr).

### Author metadata and redaction checklist

Before shipping a bundled or external plugin with `managerSummary`:
1. Confirm `manifest.id === managerSummary.id === manager.summary().id`.
2. Keep `managerSummary.description` `<= 240` characters and aligned with the fields returned in `summary`.
3. Keep steady-state `summary` payloads compact (target `< 4 KiB` so Manager never needs to truncate at the `8192`-byte ceiling).
4. Return `status: "unavailable"` with a static `reason` whenever required state or a Hexu-only capability is absent (for example on stock Paseo or before first setup).
5. Verify with unit tests that canary secrets, emails, prompts, and raw local paths cannot appear in `summary`, `warnings`, or `reason`.

## Manager tool and RPC

`manager_plugin_summaries` (`manager.plugins.summaries`):
- `action: "list"`: discovers built-in and manifest-declared summaries, returning `{ ok, action, untrusted: true, collectedAt, count, declarations }` where each declaration includes `id`, `name`, `description`, `enabled`, `installed`, `source` (`"builtin" | "manifest" | "configured"`), `hasAdapter`, and `rpcMethod` (`"manager.summary"`).
- `action: "read"` (optional `pluginId` matching `^[A-Za-z0-9_.:-]{1,200}$`, optional `timeoutMs` clamped to `200`–`3000`, default `2500`): reads one or all declared summaries in parallel, returning `{ ok, action, untrusted: true, collectedAt, count, availableCount, unavailableCount, summaries }`.

Resolution precedence and `source` values:
1. If plugins are disabled globally (`pluginsEnabled === false`) or the target plugin is disabled (`enabled === false`), Manager immediately returns `{ status: "unavailable", source: "unavailable", dataAt: null, reason }` without invoking RPCs or reading state files.
2. When an RPC caller exists (for example `paseo.invokePluginRpc`), Manager invokes `manager.summary` with `{}` first. Valid responses — including valid `status: "unavailable"` — are returned directly with `source: "plugin_rpc"`.
3. If `manager.summary` is unimplemented, errors, returns a malformed payload, mismatches `id`, or no RPC caller is available, Manager falls back to a registered built-in read-only adapter (`source: "adapter_rpc"` or `"read_only_state"`).
4. Otherwise Manager returns `{ status: "unavailable", source: "unavailable", dataAt: null, reason }`.

## Isolation, redaction, and limits

All top-level responses and per-plugin entries are marked `untrusted: true` and normalized with exact UTF-8 `byteLength`:
- **Isolation and timeouts:** parallel per-plugin `AbortController` (`2500 ms` default, `200`–`3000 ms` bounds). Errors, timeouts, malformed payloads, ID mismatches, and disabled plugins yield `{ status: "unavailable", source: "unavailable", dataAt: null, reason }` without affecting other plugins. Local fallback JSON state reads are capped at `1 MiB` (`1048576` bytes).
- **Structural bounds:** before byte-cap shrinking, Manager enforces `maxDepth: 5` (deeper values become `"[truncated]"`), `maxStringLen: 200` (object keys capped at `64` chars, descriptions/reasons at `240` chars, IDs at `120` chars), `maxArrayLen: 25`, `maxObjectKeys: 40`, and at most `5` `warnings`. Non-finite numbers (`NaN`, `Infinity`) normalize to `null`.
- **Size cap (`8192` UTF-8 bytes):** oversized results shrink progressively (`maxArrayLen`/`maxStringLen`/`maxObjectKeys` stepped down `10/120/30` → `5/80/20` → `2/60/12` → `0/40/8`, then dropping trailing summary keys), set `truncated: true`, and prepend a truncation warning (capping warnings to `3`).
- **Sensitive-key stripping (exact or suffix match, case-insensitive):** strips prototype keys (`__proto__`, `constructor`, `prototype`) and sensitive keys (`password`, `passwd`, `secret`, `client_secret`, `api_key`, `access_key`, `secret_access_key`, `private_key`, `token`, `access_token`, `refresh_token`, `id_token`, `session_token`, `auth`, `authorization`, `cookie`, `set_cookie`, `credential`, `credentials`, `bearer`, `proxy`, `email`, `identity`, `prompt`, `prompts`, `system_prompt`, `initial_prompt`, `message`, `messages`, `transcript`, `content`, `body`, `command`, `cmd`, `daemon_url`, `daemonUrl`, `home`, `credentials_path`, `api_error`, including hyphenated variants).
- **Text sanitization and redaction:** strips ANSI OSC/CSI/ESC sequences and ASCII control characters, collapses whitespace, and redacts URL userinfo credentials (`scheme://user:pass@host` → `scheme://host`), PEM private keys, `Bearer` tokens, API key prefixes (`sk-ant-...`, `sk-...`, `ghp_/gho_/ghu_/ghs_/ghr_...`, `github_pat_...`, `xox[baprs]-...`, `AKIA...`), JWTs, `key=value` / `key: value` secret assignments, and email addresses (`[email redacted]`). Manager sanitization is a defense-in-depth backstop — plugins MUST still emit only allowlisted non-secret fields.

## Initial plugin coverage

### Bundled first-party plugins (`manager.summary` in plugin)

| Plugin | `manager.summary` | Built-in fallback | Headless (no `hexu-ui`) |
| --- | --- | --- | --- |
| `agent-freeze` | Implemented in plugin (`managerSummary` in manifest) | None (uses `manager.summary` RPC) | Yes (via RPC) |
| `approval-advisor` | Implemented in plugin (`managerSummary` in manifest) | None (uses `manager.summary` RPC) | Yes (via RPC) |
| `cua-driver` | Implemented in plugin (`managerSummary` in manifest) | `<PASEO_HOME>/plugin-data/cua-driver/cua-state.json` (omits custom paths; `liveDriverChecked: false`) | Yes (RPC or persisted config/takeover) |
| `forge` | Implemented in plugin (`managerSummary` in manifest) | None (uses `manager.summary` RPC) | Yes (via RPC) |
| `parquet` | Implemented in plugin (`managerSummary` in manifest) | None (uses `manager.summary` RPC) | Yes (via RPC) |
| `sortie` | Implemented in plugin (`managerSummary` in manifest) | None (uses `manager.summary` RPC) | Yes (via RPC) |
| `visual-ask` | Implemented in plugin (`managerSummary` in manifest) | None (uses `manager.summary` RPC) | Yes (via RPC) |

### Built-in fallback adapters (Paseo and external plugins)

| Plugin (legacy ID) | `manager.summary` | Built-in fallback | Headless (no `hexu-ui`) |
| --- | --- | --- | --- |
| `yolo` (`paseo-yolo`) | Preferred if provided | `yolo.status` RPC; else `plugin-data/yolo/state.json` (fallback `plugin-data/paseo-yolo/state.json`; `historyAvailable: false`, no fake `approvedCount`) | State only; history needs RPC |
| `cleanup` (`paseo-cleanup`) | Preferred if provided | `stuck.list` RPC (omits subagent descriptions); `unavailable` without RPC | Needs RPC |
| `alias` (`paseo-alias`) | Preferred if provided | `plugin-settings/alias/aliases.json` (fallback `plugin-settings/paseo-alias/aliases.json`; names/counts only; omits expansions) | Yes |
| `daybreak` (`paseo-daybreak`) | Preferred if provided | `paseo-daybreak.*` agent metadata from `paseo.agents.list()` (omits raw errors) | Yes |
| `subscriptions` (`paseo-subscriptions`) | Preferred if provided | `subscriptions.state` RPC (`refreshUsage: false`); else `subscriptions/data/state.json` (fallback `paseo-subscriptions/data/state.json`; allowlisted non-secret fields; `usageWindowsAvailable: false`) | Registry counts; windows need RPC |
