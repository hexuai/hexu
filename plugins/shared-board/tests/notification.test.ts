import { expect, mock, spyOn, test } from "bun:test";
import contribute from "../index.server";
import { Bridge } from "../server/bridge";

test("a valid board notice asks the subscribed agent to steer", async () => {
  const notice = {
    agent: "subscriber", board: "board-id", noticeID: "notice-id",
    count: 2, scope: "workspace", owner: "workspace-id",
  };
  let tick: (() => Promise<void>) | undefined;
  const timer = spyOn(globalThis, "setInterval").mockImplementation((callback) => {
    tick = callback as () => Promise<void>;
    return setTimeout(() => {}, 60_000);
  });
  const running = Object.getOwnPropertyDescriptor(Bridge.prototype, "running")!;
  Object.defineProperty(Bridge.prototype, "running", { ...running, get: () => true });
  const call = spyOn(Bridge.prototype, "call").mockImplementation(async ({ action }) => {
    if (action === "wake") return notice;
    expect(action).toBe("checkNotice");
    return { valid: true };
  });
  const send = mock(async (_text: string, _options: { activeTurnBehavior: string }) => {});
  const stop = contribute({
    dataDir: "",
    handle: () => {},
    addHook: () => () => {},
    paseo: {
      agents: {
        ref: (id: string) => {
          expect(id).toBe(notice.agent);
          return { refresh: async () => ({ agent: { workspaceId: notice.owner } }), send };
        },
      },
      workspaces: {
        ref: (id: string) => ({ refresh: async () => ({ id }) }),
      },
    },
  } as unknown as Parameters<typeof contribute>[0]);

  try {
    await tick!();
    expect(send).toHaveBeenCalledTimes(1);
    expect(send).toHaveBeenCalledWith(
      expect.stringContaining("Board board-id: 2 new."),
      { activeTurnBehavior: "steer" },
    );
  } finally {
    stop();
    call.mockRestore();
    timer.mockRestore();
    Object.defineProperty(Bridge.prototype, "running", running);
  }
});
