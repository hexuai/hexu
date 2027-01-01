# Approval Advisor

Install and enable the plugin with `hexu plugin add "$PWD/plugins/approval-advisor" --enable` from the repository root. After the next daemon start, choose **Review pending approvals** in Manager and supply the agent ID.

The action reads the current pending approvals visible to your account. Each annotation includes the request ID, a risk level, and a reason based on structured request details. Elevated indicates execution, file modification, or a mode change. Review indicates data access or a plan that needs inspection. Unknown indicates that the request's effects are unclear. Questions are omitted.

![Manager showing Approval Advisor risk levels and reasons for three pending requests](assets/screenshot-review.png)

Use the regular approval controls to decide each request. Annotations are a snapshot, and the pending list can change after review.
