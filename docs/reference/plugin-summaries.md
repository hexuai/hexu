# Plugin read-only summary contract

This reference defines how Paseo plugins expose a read-only summary to Manager through `manager_plugin_summaries` (`manager.plugins.summaries`).

## Declaring a summary

Add an optional `managerSummary` object to `paseo-plugin.json`:

```json
{
  "id": "example-plugin",
  "managerSummary": {
    "id": "example-plugin",
    "description": "Short summary of what this plugin reports."
  }
}
```

Register a read-only RPC handler named `manager.summary` with an empty object input `{}` and return:

| Field | Type | Notes |
| --- | --- | --- |
| `version` | `1` (optional) | Contract version. |
| `id` | `string` | Must match the plugin ID; mismatches fail as `unavailable`. |
| `description` | `string` | Short summary label (capped at 240 chars). |
| `status` | `"ok" \| "unavailable"` | Return `"unavailable"` when data cannot be read instead of fabricating `0`. |
| `dataAt` | `string \| null` | ISO-8601 timestamp when the data was observed, or `null`. |
| `summary` | `object` (optional) | Compact counts, flags, and short rows (no secrets or prompt text). |
| `warnings` | `string[]` (optional) | Up to 5 short sanitized warnings. |
| `reason` | `string` (optional) | Required explanation when `status` is `"unavailable"`. |

## Manager tool and RPC

Call `manager_plugin_summaries` (RPC `manager.plugins.summaries`) with:

- `action: "list"` to discover all built-in and manifest-declared summaries with `enabled`, `installed`, `source`, `hasAdapter`, and `rpcMethod`.
- `action: "read"` with optional `pluginId` to read one plugin or all discovered summaries in parallel, plus optional `timeoutMs` (`200` to `3000`, default `2500`).

Manager prefers a plugin's `manager.summary` RPC when a plugin RPC caller is available (such as `paseo.invokePluginRpc`). If a plugin returns a valid `status: "unavailable"`, Manager preserves it. If a plugin does not implement `manager.summary` or no RPC caller is available, Manager falls back to its built-in read-only adapter when one exists.

## Isolation, redaction, and limits

All summary responses are marked `untrusted: true` and normalized before returning:

- **Timeouts and isolation:** Each plugin runs in parallel with its own `AbortController` and timeout (`2500 ms` default, `3000 ms` max). Failures, timeouts, malformed payloads, ID mismatches, and disabled plugins return `{ status: "unavailable", reason: ... }` without affecting other plugins.
- **Size cap:** Each normalized result is capped at `8192` UTF-8 bytes (`byteLength`). Oversized summaries shrink arrays, strings, and keys and set `truncated: true`.
- **Sanitization:** Strips ANSI sequences, control characters, prototype keys (`__proto__`, `constructor`, `prototype`), and sensitive keys (`password`, `secret`, `apiKey`, `token`, `auth`, `authorization`, `cookie`, `credential`, `proxy`, `email`, `prompt`, `message`, `transcript`, `content`, `body`, `command`, `home`, `daemonUrl`, `apiError`). Redacts embedded URL credentials, PEM private keys, bearer tokens, known API key prefixes, JWTs, `key=value` secrets, and email addresses.

## Initial plugin coverage

| Plugin | Standard `manager.summary` | Built-in read-only fallback | Headless without TPUI |
| --- | --- | --- | --- |
| `cua-driver` | Implemented in plugin | Reads `<PASEO_HOME>/plugin-data/cua-driver/cua-state.json` (no custom binary/socket paths; `liveDriverChecked: false`) | Yes (config and takeover) |
| `sortie` | Implemented in plugin | Calls `listSortieSessions` directly on the daemon host | Yes |
| `paseo-yolo` | Supported when plugin provides it | Calls `yolo.status` RPC; without RPC reads `plugin-data/paseo-yolo/state.json` with `historyAvailable: false` (no fake `approvedCount`) | State only; history needs RPC |
| `paseo-cleanup` | Supported when plugin provides it | Calls `stuck.list` RPC (omits subagent descriptions); returns `unavailable` without RPC | Needs RPC |
| `paseo-alias` | Supported when plugin provides it | Reads `plugin-settings/paseo-alias/aliases.json` (names and counts only; omits prompt expansions) | Yes |
| `paseo-daybreak` | Supported when plugin provides it | Reads Codex agent metadata from `paseo.agents.list()` (omits raw error text) | Yes |
| `paseo-subscriptions` | Supported when plugin provides it | Calls `subscriptions.state` RPC; without RPC reads `paseo-subscriptions/data/state.json` (allowlisted non-secret fields only; `usageWindowsAvailable: false`) | Registry counts; live windows need RPC |
