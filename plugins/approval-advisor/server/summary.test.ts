import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import path from "node:path";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import contribute from "../index.server";
import { listApprovals, managerSummary } from "../shared/contracts";

type RegisteredHandler = (input: unknown, ctx: unknown) => unknown | Promise<unknown>;

function setupApprovalAdvisor() {
  const handlers = new Map<string, RegisteredHandler>();
  const dispose = contribute({
    host: { id: "host-1", label: "Host" },
    dataDir: "/tmp",
    paseo: {},
    handle(contract: { name: string }, handler: RegisteredHandler) {
      handlers.set(contract.name, handler);
    },
    addHook: () => () => {},
  } as unknown as PluginServerContext);
  return {
    listHandler: handlers.get(listApprovals.name)!,
    summaryHandler: handlers.get(managerSummary.name)!,
    dispose,
  };
}

describe("approval-advisor manager.summary contract", () => {
  test("declares managerSummary in manifest, preserves permissions, and serves headless empty snapshot", async () => {
    const manifest = JSON.parse(
      readFileSync(path.join(import.meta.dir, "..", "paseo-plugin.json"), "utf8"),
    ) as { id: string; managerSummary?: { id: string; description: string } };
    expect(manifest.managerSummary).toMatchObject({
      id: "approval-advisor",
      description: expect.any(String),
    });
    expect(managerSummary.permissions).toEqual(["workspace.read", "daemon.manage"]);

    const { summaryHandler, dispose } = setupApprovalAdvisor();
    try {
      expect(summaryHandler).toBeDefined();
      const raw = await summaryHandler(
        {},
        {
          paseo: {
            agents: {
              list: async () => ({
                entries: [],
                pageInfo: { hasMore: false, nextCursor: null, prevCursor: null },
              }),
            },
          },
        },
      );
      const parsed = managerSummary.output.parse(raw);
      expect(parsed.id).toBe("approval-advisor");
      expect(parsed.version).toBe(1);
      expect(parsed.status).toBe("ok");
      expect(parsed.dataAt).toBeTruthy();
      expect(parsed.summary).toEqual({
        scannedAgentCount: 0,
        agentsWithPendingApprovals: 0,
        pendingApprovalCount: 0,
        pendingQuestionCount: 0,
        byRisk: { elevated: 0, review: 0, unknown: 0 },
        agents: [],
      });
    } finally {
      dispose();
    }
  });

  test("serves populated headless risk breakdown and redacts all canary secrets across agent and permission payloads", async () => {
    const shellCmdCanary = "curl -H 'Authorization: Bearer CANARY_SHELL_TOKEN' https://secret.internal";
    const titleCanary = "CANARY_AGENT_TITLE_SECRET";
    const cwdCanary = "/home/user/CANARY_PRIVATE_REPO_PATH";
    const mcpCanary = "sk-FIXTURE22163";
    const reqIdSecretCanary = "ghp_FIXTURECA0";
    const errorCanary = "CANARY_LAST_ERROR_PASSWORD=supersecret";

    const fakePaseo = {
      agents: {
        list: async () => ({
          entries: [
            {
              agent: {
                id: "agent-1",
                title: titleCanary,
                cwd: cwdCanary,
                lastError: errorCanary,
                pendingPermissions: [
                  {
                    id: "req-shell",
                    kind: "tool",
                    name: "Bash",
                    description: shellCmdCanary,
                    detail: { type: "shell", command: shellCmdCanary },
                  },
                  {
                    id: "req-read",
                    kind: "tool",
                    name: "Read",
                    detail: { type: "read", path: cwdCanary },
                  },
                  {
                    id: "req-question",
                    kind: "question",
                    prompt: "CANARY_QUESTION_SECRET",
                  },
                ],
              },
              project: null,
            },
            {
              agent: {
                id: "agent-2",
                title: "Second agent",
                attentionReason: "permission",
                // Omitted pendingPermissions triggers bounded fallback refresh
              },
              project: null,
            },
            {
              agent: {
                id: "agent-3",
                pendingPermissions: [],
              },
              project: null,
            },
          ],
          pageInfo: { hasMore: false, nextCursor: null, prevCursor: null },
        }),
        ref: (agentId: string) => ({
          refresh: async () => {
            if (agentId !== "agent-2") return null;
            return {
              agent: {
                id: "agent-2",
                pendingPermissions: [
                  {
                    id: `req-${reqIdSecretCanary}`,
                    kind: "tool",
                    detail: { type: "read" },
                    mcp: { server: "secret-mcp", apiKey: mcpCanary },
                  },
                  {
                    id: "req-mode",
                    kind: "mode",
                    detail: { mode: "CANARY_MODE_DETAIL" },
                  },
                ],
              },
            };
          },
        }),
      },
    };

    const { listHandler, summaryHandler, dispose } = setupApprovalAdvisor();
    try {
      // Existing approval-advisor.list remains untouched and works identically
      const listRes = await listHandler({ agentId: "agent-2" }, { paseo: fakePaseo });
      expect(listRes).toMatchObject({
        available: true,
        annotations: [
          { risk: "unknown", reason: "External tool effects depend on its implementation." },
          { requestId: "req-mode", risk: "elevated", reason: "Changes the agent's operating mode." },
        ],
      });

      const parsed = managerSummary.output.parse(await summaryHandler({}, { paseo: fakePaseo }));
      expect(parsed.status).toBe("ok");
      expect(parsed.summary).toMatchObject({
        scannedAgentCount: 3,
        agentsWithPendingApprovals: 2,
        pendingApprovalCount: 4,
        pendingQuestionCount: 1,
        byRisk: {
          elevated: 2,
          review: 1,
          unknown: 1,
        },
      });

      const agents = parsed.summary?.agents as Array<Record<string, unknown>>;
      expect(agents).toHaveLength(2);
      expect(agents[0]).toMatchObject({
        agentId: "agent-1",
        pendingCount: 2,
        byRisk: { elevated: 1, review: 1, unknown: 0 },
      });
      expect(agents[1]).toMatchObject({
        agentId: "agent-2",
        pendingCount: 2,
        byRisk: { elevated: 1, review: 0, unknown: 1 },
      });

      const serialized = JSON.stringify(parsed);
      for (const secret of [
        shellCmdCanary,
        "CANARY_SHELL_TOKEN",
        titleCanary,
        cwdCanary,
        mcpCanary,
        reqIdSecretCanary,
        errorCanary,
        "CANARY_QUESTION_SECRET",
        "CANARY_MODE_DETAIL",
      ]) {
        expect(serialized).not.toContain(secret);
      }
    } finally {
      dispose();
    }
  });

  test("returns unavailable without fabricating zeros when agents.list is missing or throws secrets", async () => {
    const { summaryHandler, dispose } = setupApprovalAdvisor();
    try {
      const missingApi = managerSummary.output.parse(await summaryHandler({}, { paseo: {} }));
      expect(missingApi.status).toBe("unavailable");
      expect(missingApi.dataAt).toBeNull();
      expect(missingApi.summary).toBeUndefined();
      expect(missingApi.reason).toBeTruthy();

      const throwingApi = managerSummary.output.parse(
        await summaryHandler(
          {},
          {
            paseo: {
              agents: {
                list: async () => {
                  throw new Error("Denied token=CANARY_ERR_SECRET Bearer CANARY_BEARER_ERR");
                },
              },
            },
          },
        ),
      );
      expect(throwingApi.status).toBe("unavailable");
      expect(throwingApi.dataAt).toBeNull();
      expect(throwingApi.summary).toBeUndefined();
      expect(throwingApi.reason).toBeTruthy();
      expect(JSON.stringify(throwingApi)).not.toContain("CANARY_ERR_SECRET");
      expect(JSON.stringify(throwingApi)).not.toContain("CANARY_BEARER_ERR");
    } finally {
      dispose();
    }
  });
});
