# Daybreak weekly reviews

Use these templates to create a heartbeat for an existing Daybreak agent through Manager’s schedule tool (`manager_schedule_action`).

| Template | Runs (UTC) |
| --- | --- |
| [Weekly approval review](weekly-approvals.json) | Monday at 09:00 |
| [Weekly workspace review](weekly-workspace.json) | Friday at 09:00 |

1. Copy the template's JSON into the schedule action input.
2. Add `agentId` with the ID of your Daybreak agent. Adjust `cron` and `timezone` if needed.
3. Submit with `dryRun: true` to preview, then remove `dryRun` and submit with `confirm: true` to create it. Check the schedule list for the new heartbeat and its next run.

The heartbeat uses the agent's existing configuration and waits for its first scheduled run. Install [Approval Advisor](../../../plugins/approval-advisor/README.md) for risk annotations where available.
