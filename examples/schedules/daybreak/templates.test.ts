import { expect, test } from "bun:test";
import { scheduleInput } from "../../../plugins/manager/shared/surface";
import weeklyApprovals from "./weekly-approvals.json";
import weeklyWorkspace from "./weekly-workspace.json";

test.each([
  { template: weeklyApprovals, cron: "0 9 * * 1" },
  { template: weeklyWorkspace, cron: "0 9 * * 5" },
])("$template.name serializes as a weekly heartbeat request", ({ template, cron }) => {
  const request = { ...template, agentId: "test-agent" };
  const decoded = scheduleInput.strict().parse(JSON.parse(JSON.stringify(request)));
  expect(decoded).toEqual(request);
  expect(decoded).toMatchObject({ action: "create", cron, timezone: "UTC", runOnCreate: false });
  expect(decoded.prompt).toBeTruthy();
});
