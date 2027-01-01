import { existsSync } from "node:fs";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import { getStatus, managerSummary, watchCua, type CuaStatus, type TailRemoteStatus } from "../shared/contracts";
import { packageManagers, prerequisites } from "../shared/setup";
import type { CuaDriverManager } from "./driver";
import { ImagePuller } from "./image-pull";
import type { PrivateDesktopManager } from "./private-desktop";
import { buildStatusHints, resolveTarget } from "./resolve";
import type { CuaStore } from "./store";
import type { TailRemoteManager } from "./tailremote";
import { resolveWorkspaceCwd } from "./workspace";

type Paseo = PluginServerContext["paseo"];

interface Watcher {
  workspaceId?: string;
  agentId?: string;
  paseo: Paseo;
  push: (event: CuaStatus) => Promise<void>;
  signal: AbortSignal;
}

function findPackageManager(): string | null {
  if (process.platform !== "linux") return null;
  return (
    packageManagers.find((name) => existsSync(`/usr/bin/${name}`) || existsSync(`/sbin/${name}`)) ??
    null
  );
}

function sessionDisplay(): string | null {
  if (process.env.WAYLAND_DISPLAY) return "Wayland";
  return process.env.DISPLAY ? "X11" : null;
}

export function registerStatus(
  server: PluginServerContext,
  store: CuaStore,
  driver: CuaDriverManager,
  privateDesktop: PrivateDesktopManager,
  tailremote: TailRemoteManager,
) {
  const watchers = new Set<Watcher>();
  const puller = new ImagePuller(() => void notifyWatchers());
  const packageManager = findPackageManager();

  async function inspectTargets(
    input: { workspaceId?: string; agentId?: string },
    paseo: Paseo,
    refresh: boolean,
    tailremoteOverride?: TailRemoteStatus,
  ) {
    const state = await store.load();
    const scope = {
      workspaceId: input.workspaceId,
      agentId: input.agentId,
      workspaceCwd: await resolveWorkspaceCwd(paseo, input.workspaceId),
    };
    const [local, desktop, tailremoteStatus] = await Promise.all([
      driver.inspect(state.config, refresh),
      privateDesktop.inspect(state.config, scope),
      tailremoteOverride ? Promise.resolve(tailremoteOverride) : tailremote.inspect(refresh),
    ]);
    const resolution = resolveTarget({
      state,
      agentId: input.agentId,
      workspaceId: input.workspaceId,
      local,
      privateDesktop: desktop,
    });
    return { state, scope, local, desktop, resolution, tailremoteStatus };
  }

  async function buildStatus(
    input: {
      workspaceId?: string;
      agentId?: string;
      refresh?: boolean;
      tailremoteOverride?: TailRemoteStatus;
    },
    paseo: Paseo,
  ): Promise<CuaStatus> {
    const { state, local, desktop, resolution, tailremoteStatus } = await inspectTargets(
      input,
      paseo,
      input.refresh === true,
      input.tailremoteOverride,
    );
    const hints = buildStatusHints({
      state,
      resolution,
      local,
      privateDesktop: desktop,
    });
    return {
      agentId: input.agentId ?? null,
      workspaceId: input.workspaceId ?? null,
      config: state.config,
      resolution,
      local,
      privateDesktop: { ...desktop, pull: puller.status(desktop.image) },
      takeover: state.takeover,
      hints,
      prerequisites: prerequisites({
        platform: process.platform,
        packageManager,
        driverVersion: local.version,
        driverInstalled: local.available || local.usingCustomSocket,
        displayServer: local.permissions.displayServer ?? sessionDisplay(),
        permissions: local.available ? local.permissions : null,
        runtime: desktop.runtime,
        runtimeReady: desktop.runtimeReady,
        runtimeError: desktop.error,
        image: desktop.image,
        imageReady: desktop.imageReady,
      }),
      tailremote: tailremoteStatus,
      updatedAt: new Date().toISOString(),
    };
  }

  // One round at a time: an older status must not arrive after a newer one.
  let notifying = false;
  let notifyAgain = false;
  async function notifyWatchers(refresh = false): Promise<void> {
    if (notifying) {
      notifyAgain = true;
      return;
    }
    notifying = true;
    try {
      do {
        notifyAgain = false;
        await pushStatus(refresh);
      } while (notifyAgain);
    } finally {
      notifying = false;
    }
  }

  async function pushStatus(refresh: boolean): Promise<void> {
    const active = [...watchers].filter((w) => !w.signal.aborted);
    await Promise.allSettled(
      active.map(async (watcher) => {
        const status = await buildStatus(
          {
            workspaceId: watcher.workspaceId,
            agentId: watcher.agentId,
            refresh,
          },
          watcher.paseo,
        );
        if (!watcher.signal.aborted) {
          await watcher.push(status);
        }
      }),
    );
  }

  const unsubscribeStore = store.subscribe(() => {
    void notifyWatchers(false);
  });

  server.handle(watchCua, async (input, { paseo, push, signal }) => {
    const watcher: Watcher = {
      workspaceId: input.workspaceId,
      agentId: input.agentId,
      paseo,
      push,
      signal,
    };
    watchers.add(watcher);
    const initial = await buildStatus(input, paseo);
    if (!signal.aborted) {
      await push(initial);
    }
    return () => {
      watchers.delete(watcher);
    };
  });

  server.handle(getStatus, async (input, { paseo }) => {
    return buildStatus(input, paseo);
  });

  server.handle(managerSummary, async (_input, { paseo }) => {
    try {
      const status = await buildStatus({ refresh: false }, paseo);
      return {
        version: 1 as const,
        id: "cua-driver" as const,
        description: "Computer Use target, driver, private desktop, and takeover status.",
        status: "ok" as const,
        dataAt: status.updatedAt,
        summary: {
          liveDriverChecked: true,
          defaultTarget: status.config.defaultTarget,
          effectiveTarget: status.resolution.effective,
          targetSource: status.resolution.source,
          targetReady: status.resolution.ready,
          targetReason: status.resolution.reason,
          localControlEnabled: status.config.localControlEnabled,
          localAvailable: status.local.available,
          localRunning: status.local.running,
          localDoctorOk: status.local.doctorOk,
          usingCustomBinary: status.config.customBinaryPath !== null,
          usingCustomSocket: status.local.usingCustomSocket,
          privateDesktopRuntime: status.privateDesktop.runtime,
          privateDesktopRuntimeReady: status.privateDesktop.runtimeReady,
          privateDesktopImageReady: status.privateDesktop.imageReady,
          privateDesktopState: status.privateDesktop.state,
          privateDesktopIsolation: status.privateDesktop.isolation,
          privateDesktopWorkspaceShare: status.privateDesktop.workspaceShare,
          takeoverPaused: status.takeover.paused,
          takeoverPausedAt: status.takeover.pausedAt,
          takeoverPausedBy: status.takeover.pausedBy,
          tailremoteSupported: status.tailremote?.supported ?? false,
          tailremoteInstalled: status.tailremote?.installed ?? false,
          tailremoteRunning: status.tailremote?.running ?? false,
          tailremoteMode: status.tailremote?.mode ?? null,
          hintCount: status.hints.length,
          prerequisitesMissing: (status.prerequisites ?? []).filter((p) => p.state !== "ok").map((p) => ({
            id: p.id,
            target: p.target,
            state: p.state,
          })),
        },
      };
    } catch (error) {
      return {
        version: 1 as const,
        id: "cua-driver" as const,
        description: "Computer Use target, driver, private desktop, and takeover status.",
        status: "unavailable" as const,
        dataAt: null,
        reason: error instanceof Error ? error.message.slice(0, 200) : "Computer Use status unavailable.",
      };
    }
  });

  function disposeStatus() {
    unsubscribeStore();
    watchers.clear();
  }

  return { buildStatus, inspectTargets, notifyWatchers, puller, disposeStatus };
}
