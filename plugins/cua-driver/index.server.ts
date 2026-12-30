import { createHash } from "node:crypto";
import { existsSync } from "node:fs";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import {
  capturePreview,
  controlCua,
  getStatus,
  sendInput,
  setConfig,
  setTarget,
  watchCua,
  type CuaStatus,
  type PreviewResult,
} from "./shared/contracts";
import { packageManagers, prerequisites } from "./shared/setup";
import { CuaDriverManager } from "./server/driver";
import { DesktopInput } from "./server/desktop-input";
import { ImagePuller } from "./server/image-pull";
import { containerNameFor, PrivateDesktopManager } from "./server/private-desktop";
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

export default function contribute(server: PluginServerContext) {
  const store = new CuaStore(server.dataDir);
  const driver = new CuaDriverManager(server.dataDir);
  const privateDesktop = new PrivateDesktopManager();
  const desktopInput = new DesktopInput();
  const watchers = new Set<Watcher>();
  const puller = new ImagePuller(() => void notifyWatchers(false));
  const packageManager = findPackageManager();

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

    const desktopName = containerNameFor(
      state.config.privateDesktopIsolation,
      input.workspaceId,
      input.agentId,
    );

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
        if (state.takeover.paused) await privateDesktop.setPaused(true);
        break;
      case "stop_private":
        desktopInput.close(desktopName);
        result = await privateDesktop.stop(state.config, scope);
        break;
      case "reset_private":
        desktopInput.close(desktopName);
        result = await privateDesktop.reset(state.config, scope);
        break;
      case "pull_image": {
        const desktop = await privateDesktop.inspect(state.config, scope);
        result =
          desktop.runtime && desktop.runtimeReady
            ? puller.start(desktop.runtime, desktop.image)
            : { ok: false, message: desktop.setupHint ?? "No container runtime is running." };
        break;
      }
      case "take_control": {
        await store.setTakeover(true, account.label || account.id);
        const [failures, local] = await Promise.all([
          privateDesktop.setPaused(true),
          driver.revokeAllSessions(state.config),
        ]);
        if (local.error) failures.push(`This computer: ${local.error}`);
        result = failures.length
          ? { ok: false, message: `An agent may still act on a screen. ${failures.join("; ")}` }
          : { ok: true, message: null };
        break;
      }
      case "release_control": {
        desktopInput.close();
        await store.setTakeover(false, null);
        const failures = await privateDesktop.setPaused(false);
        result = failures.length
          ? { ok: false, message: `A desktop is still paused. ${failures.join("; ")}` }
          : { ok: true, message: "The agent has control again." };
        break;
      }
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

  server.handle(capturePreview, async (input, { paseo }): Promise<PreviewResult> => {
    const state = await store.load();
    const scope = {
      workspaceId: input.workspaceId,
      agentId: input.agentId,
      workspaceCwd: await resolveWorkspaceCwd(paseo, input.workspaceId),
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
    const target = wanted === "auto" ? resolution.effective : wanted;
    if (target !== "this-computer" && target !== "private-desktop") {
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

    const { runtime, containerName } = desktop;
    const take = async () =>
      target === "private-desktop"
        ? runtime && desktop.state === "running"
          ? privateDesktop.capture(runtime, containerName, input.maxDimension)
          : privateDesktop.capturePreview(state.config, scope, input.maxDimension)
        : // Read again, as the user may turn local control off while this waits.
          driver.captureLocalPreview((await store.load()).config, input.maxDimension);

    const deadline = Date.now() + (input.waitMs ?? 0);
    for (;;) {
      const shot = await take();
      if (!shot.ok || shot.base64 === null) return shot;
      const hash = createHash("sha256").update(shot.base64).digest("hex");
      if (hash !== input.knownHash) return { ...shot, hash };
      const pause = input.intervalMs ?? 500;
      if (Date.now() + pause >= deadline) {
        return { ...shot, base64: null, hash, unchanged: true };
      }
      await new Promise((resolve) => setTimeout(resolve, pause));
    }
  });

  // One after the other, so that events arrive in order and a desktop gets one connection.
  let inputQueue: Promise<unknown> = Promise.resolve();
  server.handle(sendInput, (input) => {
    const sent = inputQueue.then(async () => {
      const state = await store.load();
      if (!state.takeover.paused) {
        return { ok: false, error: "Take control before you use the agent's desktop." };
      }
      const name = containerNameFor(
        state.config.privateDesktopIsolation,
        input.workspaceId,
        input.agentId,
      );
      if (!desktopInput.isOpen(name)) {
        const desktop = await privateDesktop.inspect(state.config, input);
        if (!desktop.runtime || desktop.state !== "running") {
          return { ok: false, error: "Its own desktop is not running." };
        }
        const error = await desktopInput.open(desktop.runtime, name);
        if (error !== null) return { ok: false, error: `The desktop takes no input: ${error}` };
      }
      const error = desktopInput.send(name, input.events);
      return { ok: error === null, error };
    });
    inputQueue = sent.catch(() => {});
    return sent;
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

    if (resolution.ready && resolution.effective === "private-desktop" && desktop.runtime) {
      const error = await privateDesktop.ensureDriver(
        desktop.runtime,
        desktop.containerName,
        15_000,
      );
      if (error) console.error("Computer use:", error);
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
    desktopInput.close();
    void puller.dispose();
    void driver.dispose();
  };
}
