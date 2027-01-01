# Plugin read-only summary contract

Defines how Paseo plugins expose read-only summaries to Manager via `manager_plugin_summaries` (`manager.plugins.summaries`).

## Declaring a summary

Add optional `managerSummary` in `paseo-plugin.json`:

```json
{
  "id": "example-plugin",
  "managerSummary": {
    "id": "example-plugin",
    "description": "Short summary of what this plugin reports."
  }
}
```

Discovery ignores declarations unless the configuration key, manifest ID and `managerSummary.id` match. Built-in adapters remain available under their own IDs.

Register read-only RPC `manager.summary` (input `{}`), returning:
- `version` (`1`, opt): contract version.
- `id` (`string`): MUST match plugin ID (mismatch → `unavailable`).
- `description` (`string`): label (<=240 chars).
- `status` (`"ok" | "unavailable"`): return `"unavailable"` when unreadable (never fabricate `0`).
- `dataAt` (`string | null`): ISO-8601 observation time or `null`.
- `summary` (`object`, opt): compact counts/flags/short rows (no secrets/prompts).
- `warnings` (`string[]`, opt): <=5 short sanitized warnings.
- `reason` (`string`, opt): required when `status` is `"unavailable"`.

## Manager tool and RPC

`manager_plugin_summaries` (`manager.plugins.summaries`):
- `action: "list"`: discovers built-in + manifest-declared summaries (`enabled`, `installed`, `source`, `hasAdapter`, `rpcMethod`).
- `action: "read"` (opt `pluginId`, opt `timeoutMs` `200`–`3000`, default `2500`): reads one or all in parallel.

Precedence: prefers plugin `manager.summary` RPC when RPC caller exists (e.g. `paseo.invokePluginRpc`), preserving valid `status: "unavailable"`. A missing caller or failed RPC can fall back to a built-in adapter. A malformed reply or ID mismatch returns `unavailable` without fallback.

## Isolation, redaction, and limits

Responses are marked `untrusted: true` and normalized:
- **Isolation/timeouts:** parallel per-plugin `AbortController` (`2500 ms` default, `3000 ms` max). Errors, timeouts, malformed payloads, ID mismatches, and disabled plugins yield `{ status: "unavailable", reason }` without affecting others.
- **Size cap:** `8192` UTF-8 bytes (`byteLength`); oversized results shrink arrays/strings/keys and set `truncated: true`.
- **Sanitization:** strips ANSI, control chars, prototype keys (`__proto__`, `constructor`, `prototype`), and sensitive keys (`password`, `secret`, `apiKey`, `token`, `auth`, `authorization`, `cookie`, `credential`, `proxy`, `email`, `prompt`, `message`, `transcript`, `content`, `body`, `command`, `home`, `daemonUrl`, `apiError`). Redacts URL credentials, PEM private keys, bearer tokens, API key prefixes, JWTs, `key=value` secrets, and emails.

## Initial plugin coverage

| Plugin | `manager.summary` | Built-in fallback | Headless (no TPUI) |
| --- | --- | --- | --- |
| `cua-driver` | Implemented in plugin | `<PASEO_HOME>/plugin-data/cua-driver/cua-state.json` (omits custom paths; `liveDriverChecked: false`) | Yes (config/takeover) |
| `sortie` | Implemented in plugin | `listSortieSessions` on daemon host | Yes |
| `paseo-yolo` | Supported if provided | `yolo.status` RPC; else `plugin-data/paseo-yolo/state.json` (`historyAvailable: false`, no fake `approvedCount`) | State only; history needs RPC |
| `paseo-cleanup` | Supported if provided | `stuck.list` RPC (omits subagent descriptions); `unavailable` without RPC | Needs RPC |
| `paseo-alias` | Supported if provided | `plugin-settings/paseo-alias/aliases.json` (names/counts only; omits expansions) | Yes |
| `paseo-daybreak` | Supported if provided | Codex metadata from `paseo.agents.list()` (omits raw errors) | Yes |
| `paseo-subscriptions` | Supported if provided | `subscriptions.state` RPC; else `paseo-subscriptions/data/state.json` (allowlisted non-secret fields; `usageWindowsAvailable: false`) | Registry counts; windows need RPC |
