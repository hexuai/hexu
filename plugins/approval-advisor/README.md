# Approval Advisor

Install and enable the plugin with `hexu plugin add "$PWD/plugins/approval-advisor" --enable` from the repository root. After the next daemon start, choose **Review pending approvals** in Manager and supply the agent ID.

The action reads the current pending approvals visible to your account. Each annotation includes the request ID, a risk level, and a reason based on structured request details. Elevated indicates execution, file modification, or a mode change. Review indicates data access or a plan that needs inspection. Unknown indicates that the request's effects are unclear. Questions are omitted.

![Manager showing Approval Advisor risk levels and reasons for three pending requests](assets/screenshot-review.png)

Use the regular approval controls to decide each request. Annotations are a snapshot, and the pending list can change after review.

## Turn advisories

Approval Advisor watches completed tool results during each turn. After four consecutive identical or alternating failures, it records a loop warning and sends a notification. A successful call breaks the sequence. Adjust the threshold in the plugin's settings.

**Enable post-turn critique** is off by default. When enabled, it reviews observed tool calls in completed turns and records an advisory when an edit contains conflict markers, verification fails, or a recognized edit has no later verification command. The check uses tool metadata and command names. Results appear in the agent's latest timeline entries and in **Approval Advisor** under Tools. Advisories are informational and agent execution continues if review or delivery fails.
