import type { PluginServerContext } from "@getpaseo/plugin/server";
import {
  capturePreview,
  controlCua,
  getStatus,
  setConfig,
  setTarget,
  watchCua,
  type CuaStatus,
} from "./shared/contracts";
import { CuaDriverManager } from "./server/driver";
import { PrivateDesktopManager } from "./server/private-desktop";
import {
  applySessionOpenCua,
  buildStatusHints,
  resolveTarget,
} from "./server/resolve";
import { CuaStore } from "./server/store";

type Paseo = PluginServerContext["paseo"];

interface Watcher {
  workspaceId?: string;
  agentId?: string;
  paseo: Paseo;
  push: (event: CuaStatus) => Promise<void>;
  signal: AbortSignal;
}

async function resolveWorkspaceCwd(
  paseo: Paseo,
  workspaceId?: string,
): Promise<string | null> {
  if (!workspaceId) return null;
  try {
    const workspace = await paseo.workspaces.ref(workspaceId).refresh();
    return workspace?.cwd ?? null;
  } catch {
    return null;
  }
}

export default function contribute(server: PluginServerContext) {
  const store = new CuaStore(server.dataDir);
  const driver = new CuaDriverManager(server.dataDir);
  const privateDesktop = new PrivateDesktopManager();
  const watchers = new Set<Watcher>();

  async function buildStatus(
    input: { workspaceId?: string; agentId?: string; refresh?: boolean },
    paseo: Paseo,
  ): Promise<CuaStatus> {
    const state = await store.load();
    const workspaceCwd = await resolveWorkspaceCwd(paseo, input.workspaceId);
    const [local, desktop] = await Promise.all([
      driver.inspect(state.config, input.refresh === true),
      privateDesktop.inspect(state.config, {
        workspaceId: input.workspaceId,
        agentId: input.agentId,
        workspaceCwd,
      }),
    ]);
    const resolution = resolveTarget({
      state,
      agentId: input.agentId,
      workspaceId: input.workspaceId,
      local,
      privateDesktop: desktop,
    });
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
      privateDesktop: desktop,
      takeover: state.takeover,
      hints,
      updatedAt: new Date().toISOString(),
    };
  }

  async function notifyWatchers(refresh = false): Promise<void> {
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

  server.handle(setTarget, async (input, { paseo }) => {
    await store.setTarget({
      scope: input.scope,
      target: input.target,
      workspaceId: input.workspaceId,
      agentId: input.agentId,
    });
    return buildStatus(input, paseo);
  });

  server.handle(setConfig, async (input, { paseo }) => {
    const { before, after } = await store.setConfigWithDiff(input.patch);
    const binaryOrSocketChanged =
      before.config.customBinaryPath !== after.config.customBinaryPath ||
      before.config.customSocketPath !== after.config.customSocketPath;
    if (binaryOrSocketChanged) {
      driver.invalidateCache();
    }
    if (before.config.localControlEnabled && !after.config.localControlEnabled) {
      const stopRes = await driver.stopLocal(after.config);
      if (!stopRes.ok) {
        throw new Error(
          stopRes.message ?? "Local control was disabled, but stopping the local driver failed.",
        );
      }
    }
    return buildStatus(
      {
        workspaceId: input.workspaceId,
        agentId: input.agentId,
        refresh: binaryOrSocketChanged,
      },
      paseo,
    );
  });

  server.handle(controlCua, async (input, { account, paseo }) => {
    const state = await store.load();
    const workspaceCwd = await resolveWorkspaceCwd(paseo, input.workspaceId);
    const scope = {
      workspaceId: input.workspaceId,
      agentId: input.agentId,
      workspaceCwd,
    };

    let result: { ok: boolean; message: string | null };
    switch (input.action) {
      case "start_local":
        result = await driver.startLocal(state.config);
        break;
      case "stop_local":
        result = await driver.stopLocal(state.config);
        break;
      case "start_private":
        result = await privateDesktop.start(state.config, scope);
        break;
      case "stop_private":
        result = await privateDesktop.stop(state.config, scope);
        break;
      case "reset_private":
        result = await privateDesktop.reset(state.config, scope);
        break;
      case "take_control": {
        await store.setTakeover(true, account.label || account.id);
        const [localRevoke, privateRevoke] = await Promise.all([
          driver.revokeAllSessions(state.config),
          privateDesktop.revokeAllSessions(state.config, scope),
        ]);
        const failures: string[] = [];
        if (!localRevoke.ok && localRevoke.error) failures.push(`local: ${localRevoke.error}`);
        if (!privateRevoke.ok && privateRevoke.error) failures.push(`private desktop: ${privateRevoke.error}`);
        result =
          failures.length === 0
            ? {
                ok: true,
                message: "You have control. Agent screen actions are paused.",
              }
            : {
                ok: false,
                message: `New sessions are paused, but active sessions could not be revoked (${failures.join("; ")}).`,
              };
        break;
      }
      case "release_control":
        await store.setTakeover(false, null);
        result = {
          ok: true,
          message: "Control handed back to agents.",
        };
        break;
      case "refresh_diagnostics":
        driver.invalidateCache();
        result = { ok: true, message: "Diagnostics refreshed." };
        break;
    }

    const status = await buildStatus(
      {
        workspaceId: input.workspaceId,
        agentId: input.agentId,
        refresh: true,
      },
      paseo,
    );
    void notifyWatchers(false);
    return {
      ok: result.ok,
      message: result.message,
      status,
    };
  });

  server.handle(capturePreview, async (input, { paseo }) => {
    const state = await store.load();
    const workspaceCwd = await resolveWorkspaceCwd(paseo, input.workspaceId);
    const scope = {
      workspaceId: input.workspaceId,
      agentId: input.agentId,
      workspaceCwd,
    };
    const [local, desktop] = await Promise.all([
      driver.inspect(state.config, false),
      privateDesktop.inspect(state.config, scope),
    ]);
    const resolution = resolveTarget({
      state,
      agentId: input.agentId,
      workspaceId: input.workspaceId,
      local,
      privateDesktop: desktop,
    });

    const wanted = input.target ?? "auto";
    const resolvedTarget =
      wanted === "this-computer" || wanted === "private-desktop"
        ? wanted
        : resolution.effective === "this-computer" ||
            resolution.effective === "private-desktop"
          ? resolution.effective
          : null;

    if (!resolvedTarget) {
      return {
        ok: false,
        target: null,
        mime: null,
        base64: null,
        width: null,
        height: null,
        capturedAt: null,
        error:
          resolution.reason ??
          "Select and start This computer or Its own desktop to preview.",
      };
    }

    const maxDim = input.maxDimension ?? 1280;
    if (resolvedTarget === "private-desktop") {
      return privateDesktop.capturePreview(state.config, scope, maxDim);
    }
    return driver.captureLocalPreview(state.config, maxDim);
  });

  const removeHook = server.addHook("agent.open.before", async ({ request }) => {
    if (request.purpose !== "interactive" || !request.capabilities.mcpServers) {
      return;
    }
    const state = await store.load();
    let local = await driver.inspect(state.config, false);
    const desktop = await privateDesktop.inspect(state.config, {
      workspaceId: request.workspaceId,
      agentId: request.agentId,
      workspaceCwd: request.cwd,
    });
    const resolution = resolveTarget({
      state,
      agentId: request.agentId,
      workspaceId: request.workspaceId,
      local,
      privateDesktop: desktop,
    });

    if (
      resolution.ready &&
      resolution.effective === "this-computer" &&
      !local.running &&
      !local.usingCustomSocket
    ) {
      const started = await driver.startLocal(async () => (await store.load()).config);
      if (started.ok) {
        local = await driver.inspect((await store.load()).config, true);
      }
    }

    const latestState = await store.load();
    const latestResolution = resolveTarget({
      state: latestState,
      agentId: request.agentId,
      workspaceId: request.workspaceId,
      local,
      privateDesktop: desktop,
    });

    return applySessionOpenCua({
      request,
      state: latestState,
      resolution: latestResolution,
      local,
      manifest: driver.getManifest(),
      privateDesktop: desktop,
    });
  });

  return () => {
    removeHook();
    unsubscribeStore();
    watchers.clear();
    void driver.dispose();
  };
}
