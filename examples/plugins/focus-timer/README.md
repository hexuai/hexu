# Focus Timer

Cross-host focus and break timer demonstrating the Paseo React Native adapter, composer dock pill, typed persistent daemon settings with optimistic revision checks, and `managerActions` filtering.

| Field | Value |
| --- | --- |
| **Plugin ID** | `focus-timer` |
| **Adapter pattern** | Paseo React Native (`index.client.tsx` + `index.server.ts` + `shared/contracts.ts`) |
| **Supported hosts** | **Hexu** (compiled via the `hexu-ui` Paseo adapter) **and** **upstream Paseo** (desktop, mobile, and web) |
| **Manifest** | [paseo-plugin.json](paseo-plugin.json) (`requirements.paseo: ">=0.22.4"`) |
| **State** | Host-scoped `focusMinutes` / `breakMinutes` settings persist on the daemon; active timer session stays in memory (resets on reload) |

## Entry points & metadata

- [paseo-plugin.json](paseo-plugin.json): Declares `id: "focus-timer"`, `requirements.paseo: ">=0.22.4"`, and `managerActions` classifying timer RPCs while hiding raw settings RPCs.
- [shared/contracts.ts](shared/contracts.ts): Defines host-scoped `preferences` (`defineSettings`, `focusMinutes`: `1..120` default `25`; `breakMinutes`: `1..60` default `5`) and RPCs (`timer.status`, `timer.start`, `timer.stop`).
- [index.client.tsx](index.client.tsx): Registers a main screen (`timer`), a composer pill item (`TimerPill`, polling every 2 seconds via TanStack Query with completion toasts), and a revision-checked settings screen (`timer-settings`).
- [index.server.ts](index.server.ts): Registers `preferences` via `server.registerSettings`, validates durations server-side on start, and serves countdown state.

### Manager actions (`paseo-plugin.json`)

| Action ID | Effect / Visibility | Input | Purpose |
| --- | --- | --- | --- |
| `timer.status` | `read` | `{}` | Read current phase, state, and remaining seconds |
| `timer.start` | `change` | `{ phase?: "focus" \| "break" }` (defaults to `"focus"`) | Start a session using saved durations |
| `timer.stop` | `change` | `{}` | Stop the active timer |
| `settings.focus-timer.read` | `hidden: true` | — | Hidden from Manager |
| `settings.focus-timer.change` | `hidden: true` | — | Hidden from Manager |

## Try it locally

From the `hexu` checkout root:

```bash
hexu plugin discover "$PWD/examples/plugins/focus-timer" --json

# Hexu local linked development
hexu plugin add "$PWD/examples/plugins/focus-timer" --link --enable

# Upstream Paseo (or add --host localhost:6778 for a test daemon)
paseo plugin install "$PWD/examples/plugins/focus-timer"
```

- In `hexu-ui` (Linux), enable **Settings -> Experimental -> Compiled plugins**, select **Compile** beside `focus-timer`, then click the **Focus timer** composer pill or open **Timer settings**.
- In upstream Paseo, open the composer pill or plugin settings directly on web, desktop, or mobile.
- Reload server changes with `hexu plugin reload focus-timer` (or `paseo plugin reload focus-timer`).

## Related docs

- [Plugin examples](../README.md)
- [Write and ship a plugin](../../../docs/guides/writing-plugins.md)
- [Plugin interface reference](../../../docs/reference/plugin-interface.md)
