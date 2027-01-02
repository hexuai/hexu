# Approval Advisor

Show advisory risk annotations on pending approvals.

![Manager showing Approval Advisor risk levels and reasons for three pending requests](assets/screenshot-review.png)

## Plugin metadata

| Field | Value |
| --- | --- |
| **Plugin ID** | `approval-advisor` |
| **Display name** | Approval Advisor |
| **Summary** | Show advisory risk annotations on pending approvals. |
| **Minimum daemon (`requirements.paseo`)** | `>=0.23.2` |
| **Entrypoints** | `index.server.ts` (headless server-only) |

## Host compatibility

- **Hexu (`hexu-ui` / `hexu-server` / `hexu-cli`):** Full support. Runs on `hexu-server` (`>=0.23.2`). Because `approval-advisor` has no client entry, `hexu-ui` compiles a headless Manager bridge for its opted-in RPC action when **Settings → Experimental → Compiled plugins** is enabled; `manager.summary` works headlessly without a desktop window.
- **Upstream Paseo (desktop / mobile / web / daemon `>=0.23.2`):** The daemon server (`index.server.ts`) and RPCs (`approval-advisor.list`, `manager.summary`) load via `paseo-plugin.json`. Upstream Paseo ignores the additive `managerSummary` and `managerActions` manifest fields and does not display a built-in UI screen for this headless plugin.

## Install and reload

From the `hexu` repository root:

- **Hexu CLI:**
  ```sh
  hexu plugin add "$PWD/plugins/approval-advisor" --enable
  # For a linked development checkout:
  hexu plugin add "$PWD/plugins/approval-advisor" --link --enable
  # Reload after server edits:
  hexu plugin reload approval-advisor
  ```
  On `hexu-ui`, enable **Settings → Experimental → Compiled plugins** to compile the Manager action bridge, then choose **Review pending approvals** in Manager and supply an `agentId`.
- **Upstream Paseo CLI:**
  ```sh
  paseo plugin install "$PWD/plugins/approval-advisor"
  # Reload after updates:
  paseo plugin reload approval-advisor
  ```

## Manager integration

- **`managerSummary` (`approval-advisor`):** Registered via the read-only `manager.summary` RPC and available headlessly through `manager_plugin_summaries`. Reports pending agent approval counts grouped by advisory risk level (`elevated`, `review`, `unknown`).
- **`managerActions`:**

  | Action ID | Title | Effect | RPC bridge | Description |
  | --- | --- | --- | --- | --- |
  | `approval-advisor.list` | Review pending approvals | `read` | `"rpc": true` | Annotate an agent's pending approvals (`{ "agentId": "<id>" }`). |

  No `change` actions are exposed.

## Risk annotations

The action reads the current pending approvals visible to your account. Each annotation includes the request ID, a risk level, and a reason based on structured request details:

- **Elevated:** Execution, file modification, or a mode change.
- **Review:** Data access or a plan that needs inspection.
- **Unknown:** Request effects are unclear.

Questions are omitted.

## Permissions and safety

- **Caller-scoped permissions:** `approval-advisor.list` declares `"workspace.read"` and inspects approvals through `context.paseo`, so non-owner collaborators only see agents their account is permitted to read. `manager.summary` requires `["workspace.read", "daemon.manage"]` and redacts credential-like tokens and email addresses from IDs and error text.
- **Advisory only:** Annotations are a point-in-time snapshot and never approve or deny requests on your behalf. Use the regular approval controls to decide each request, as the pending list can change after review.

## Further reading

- [Write and ship a plugin](../../docs/guides/writing-plugins.md)
- [`hexu-ui` plugin interface](../../docs/reference/plugin-interface.md)
- [Plugin summaries contract](../../docs/reference/plugin-summaries.md)
