# Forge

Review GitHub pull requests and GitLab merge requests from the native Forge Tools page.

![Forge showing GitHub and GitLab repositories and five open pull requests](assets/screenshot-inbox.png)

## Plugin metadata

| Field | Value |
| --- | --- |
| **Plugin ID** | `forge` |
| **Display name** | Forge |
| **Summary** | Review GitHub pull requests and GitLab merge requests. |
| **Minimum daemon (`requirements.paseo`)** | `>=0.23.0` |
| **Entrypoints** | `index.server.ts`, `index.hexu.tsx` (native Hexu UI) |

## Host compatibility

- **Hexu (`hexu-ui` / `hexu-server` / `hexu-cli`):** Full support. `hexu-ui` compiles `index.hexu.tsx` into the native **Forge** Tools page and `/forge` slash command when **Settings → Experimental → Compiled plugins** is enabled and Forge is compiled in **Settings → Plugins**.
- **Upstream Paseo (desktop / mobile / web / daemon `>=0.23.0`):** The daemon server (`index.server.ts`) and RPCs (`forge.*`, `manager.summary`) load via `paseo-plugin.json`. No Paseo React Native client (`index.client.tsx`) is shipped, so upstream Paseo desktop, mobile, and web do not render a built-in Forge UI screen.

## Install and reload

From the `hexu` repository root:

- **Hexu CLI:**
  ```sh
  hexu plugin add "$PWD/plugins/forge" --enable
  # For a linked development checkout:
  hexu plugin add ./plugins/forge --plugin forge --link --enable
  # Reload after server edits:
  hexu plugin reload forge
  ```
  Turn on **Settings → Experimental → Compiled plugins**, compile Forge in **Settings → Plugins**, then open **Forge** under Tools or run `/forge`.
- **Upstream Paseo CLI:**
  ```sh
  paseo plugin install "$PWD/plugins/forge"
  # Reload after updates:
  paseo plugin reload forge
  ```

## Manager integration

- **`managerSummary` (`forge`):** Registered via the read-only `manager.summary` RPC and available headlessly through `manager_plugin_summaries`. Reports configured Forge GitHub/GitLab projects, auth readiness, and local review progress.
- **`managerActions`:** None declared in `paseo-plugin.json`. In `hexu-ui` (with compiled plugins enabled), the native client registers `forge.open` (**Open forge inbox**, `/forge`) via `ui.action`.

## Set up

Set these variables in the daemon's launch environment. Supply credentials through the service's secret injection mechanism.

| Variable | Value |
| --- | --- |
| `HEXU_FORGE_GITHUB_REPOS` | Comma-separated `owner/repository` paths |
| `HEXU_FORGE_GITHUB_TOKEN` | GitHub token with pull request read/write permission for those repositories |
| `HEXU_FORGE_GITLAB_PROJECTS` | Comma-separated `group/project` or `group/subgroup/project` paths |
| `HEXU_FORGE_GITLAB_TOKEN` | GitLab token with `api` scope and access to those projects |

## Review

1. Select a project and an inbox state. Apply a title, author, or number filter to the paged results.
2. Open a change, select a file, and mark it viewed. A new revision starts a new viewed count. Large or binary diffs may be unavailable through the API.
3. Select a line number and post an inline comment. It publishes immediately.
4. Submit a review summary, approval, or GitHub change request. GitLab summaries publish as merge request notes.
5. With a session selected, choose **Link current session**. Copy the stored session URL to open it through the desktop deep-link handler, or find the session by ID in Hexu.

## Permissions and safety

- **Permissions:** All `forge.*` RPCs and `manager.summary` default to daemon-owner `daemon.manage` access.
- **Shared forge identity:** The daemon uses one identity per forge. Enable this plugin only on a daemon whose users may exercise those accounts' review permissions.
- **Outbound writes and state:** The plugin uses the configured tokens for outbound GitHub/GitLab API requests, and inline comments or submitted reviews publish immediately. Its local state file records file paths, revision SHAs, and session links.

## Test

Run the mock suite with `bun test plugins/forge` from the `hexu` repository root.

## Further reading

- [Write and ship a plugin](../../docs/guides/writing-plugins.md)
- [`hexu-ui` plugin interface](../../docs/reference/plugin-interface.md)
- [Plugin summaries contract](../../docs/reference/plugin-summaries.md)
