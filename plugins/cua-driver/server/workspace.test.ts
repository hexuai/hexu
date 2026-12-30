import { expect, test } from "bun:test";
import { resolveWorkspaceCwd } from "./workspace";

test("uses the refreshed workspace directory for a private desktop mount", async () => {
  const paseo = {
    workspaces: {
      ref: (id: string) => ({
        refresh: async () => (id === "feature" ? { workspaceDirectory: "/repo/worktree" } : null),
      }),
    },
  };
  expect(await resolveWorkspaceCwd(paseo, "feature")).toBe("/repo/worktree");
  expect(await resolveWorkspaceCwd(paseo, "missing")).toBeNull();
});

test("leaves the directory unset without a workspace or when refresh fails", async () => {
  let refreshes = 0;
  const paseo = {
    workspaces: {
      ref: () => ({
        async refresh() {
          refreshes++;
          throw new Error("disconnected");
        },
      }),
    },
  };
  expect(await resolveWorkspaceCwd(paseo)).toBeNull();
  expect(refreshes).toBe(0);
  expect(await resolveWorkspaceCwd(paseo, "feature")).toBeNull();
  expect(refreshes).toBe(1);
});
