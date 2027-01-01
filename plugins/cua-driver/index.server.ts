import { createHash } from "node:crypto";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import {
  capturePreview,
  controlCua,
  sendInput,
  setConfig,
  setTarget,
  type PreviewResult,
  type TailRemoteStatus,
} from "./shared/contracts";
import { ApprovalPause, PENDING_INPUT_MESSAGE } from "./server/approval-pause";
import { CuaDriverManager } from "./server/driver";
import { DesktopInput } from "./server/desktop-input";
import { containerNameFor, PrivateDesktopManager } from "./server/private-desktop";
import { allowsSessionOpenCua, applySessionOpenCua, resolveTarget } from "./server/resolve";
import { ShmBridgeManager } from "./server/shm-bridge";
import { CuaStore } from "./server/store";
import { registerStatus } from "./server/status";
import { desktopWire, streamDesktop } from "./server/stream-contracts";
import { TailRemoteManager } from "./server/tailremote";
import { decodeWirePacket, VncStreamManager } from "./server/vnc-stream";
import { resolveWorkspaceCwd } from "./server/workspace";

export default function contribute(server: PluginServerContext) {
  const store = new CuaStore(server.dataDir);
  const driver = new CuaDriverManager(server.dataDir);
  const shmBridges = new ShmBridgeManager();
  const privateDesktop = new PrivateDesktopManager({ shmDir: shmBridges.hostDir() });
  const tailremote = new TailRemoteManager();
  const desktopInput = new DesktopInput();
  const vncStreams = new VncStreamManager();
  const { buildStatus, inspectTargets, notifyWatchers, puller, disposeStatus } =
    registerStatus(server, store, driver, privateDesktop, tailremote);

  const approvalPause = new ApprovalPause();
  let pauseUpdates: Promise<unknown> = Promise.resolve();
  function syncPrivatePause() {
    const update = pauseUpdates.then(async () => {
      const { takeover } = await store.load();
      const pending = approvalPause.paused;
      shmBridges.setControlAllowed(takeover.paused && !pending);
      return privateDesktop.setPaused(takeover.paused || pending);
    });
    pauseUpdates = update.catch((error) => console.error("Computer use:", error));
    return update;
  }

  async function updateApprovalPause(update: () => void) {
    const before = approvalPause.paused;
    update();
    if (before === approvalPause.paused) return;
    if (approvalPause.paused) {
      desktopInput.close();
      vncStreams.closeControlStreams();
      shmBridges.setControlAllowed(false);
    }
    try {
      const failures = await syncPrivatePause();
      if (failures.length) console.error("Computer use:", failures.join("; "));
    } catch (error) {
      console.error("Computer use:", error);
    }
  }

  const pauseHooks = [
    server.addHook("agent.permission.before", ({ agent, request }) =>
      updateApprovalPause(() => approvalPause.request(agent.id, request.id))),
    server.addHook("agent.permission.after", ({ agent, requestId }) =>
      updateApprovalPause(() => approvalPause.resolve(agent.id, requestId))),
    server.addHook("agent.close.after", ({ agent }) =>
      updateApprovalPause(() => approvalPause.clear(agent.id))),
    server.addHook("agent.archive.after", ({ agent }) =>
      updateApprovalPause(() => approvalPause.clear(agent.id))),
  ];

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
    let tailremoteOverride: TailRemoteStatus | undefined;
    switch (input.action) {
      case "start_local":
        result = await driver.startLocal(state.config);
        break;
      case "stop_local":
        result = await driver.stopLocal(state.config);
        break;
      case "start_private":
        result = await privateDesktop.start(state.config, scope);
        if (state.takeover.paused || approvalPause.paused) await syncPrivatePause();
        break;
      case "stop_private":
        desktopInput.close(desktopName);
        vncStreams.closeByContainer(desktopName);
        shmBridges.close(desktopName);
        result = await privateDesktop.stop(state.config, scope);
        break;
      case "reset_private":
        desktopInput.close(desktopName);
        vncStreams.closeByContainer(desktopName);
        shmBridges.close(desktopName);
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
          syncPrivatePause(),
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
        vncStreams.closeControlStreams();
        shmBridges.setControlAllowed(false);
        await store.setTakeover(false, null);
        const failures = await syncPrivatePause();
        result = failures.length
          ? { ok: false, message: `A desktop is still paused. ${failures.join("; ")}` }
          : { ok: true, message: "The agent has control again." };
        break;
      }
      case "refresh_diagnostics":
        driver.invalidateCache();
        privateDesktop.invalidateRuntimeCache();
        tailremote.invalidateCache();
        result = { ok: true, message: "Diagnostics refreshed." };
        break;
      case "tailremote_refresh": {
        tailremote.invalidateCache();
        tailremoteOverride = await tailremote.inspect(true);
        result = { ok: true, message: "TailRemote status refreshed." };
        break;
      }
      case "tailremote_start": {
        const res = await tailremote.start();
        tailremoteOverride = res.status;
        result = { ok: res.ok, message: res.message };
        break;
      }
      case "tailremote_stop": {
        const res = await tailremote.stop();
        tailremoteOverride = res.status;
        result = { ok: res.ok, message: res.message };
        break;
      }
    }

    const isTailRemoteAction = tailremoteOverride !== undefined;
    const status = await buildStatus(
      {
        workspaceId: input.workspaceId,
        agentId: input.agentId,
        refresh: !isTailRemoteAction,
        tailremoteOverride,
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
    const { state, scope, desktop, resolution } = await inspectTargets(input, paseo, false);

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

  server.handle(streamDesktop, async (input, { push, signal }) => {
    const state = await store.load();
    const mode = input.mode ?? "preview";
    if (mode === "control" && (!state.takeover.paused || approvalPause.paused)) {
      await push({
        type: "error",
        message: approvalPause.paused ? PENDING_INPUT_MESSAGE : "Take control before you use the agent's desktop.",
      });
      return () => {};
    }
    const desktop = await privateDesktop.inspect(state.config, input);
    if (signal.aborted) return () => {};
    if (!desktop.runtime || desktop.state !== "running") {
      await push({
        type: "error",
        message: "Its own desktop is not running. Start it to see its screen.",
      });
      return () => {};
    }
    if (input.preferShm) {
      const shm = await shmBridges.acquire({
        runtime: desktop.runtime,
        containerName: desktop.containerName,
        controlAllowed: mode === "control" && state.takeover.paused && !approvalPause.paused,
      });
      if (signal.aborted) {
        shm?.release();
        return () => {};
      }
      if (shm) {
        if (approvalPause.paused) shmBridges.setControlAllowed(false);
        await push({
          type: "ready",
          containerName: desktop.containerName,
          shm: shm.endpoint,
        });
        const onAbort = () => shm.release();
        signal.addEventListener("abort", onAbort, { once: true });
        return () => {
          signal.removeEventListener("abort", onAbort);
          shm.release();
        };
      }
    }
    return vncStreams.open({
      streamId: input.streamId,
      runtime: desktop.runtime,
      containerName: desktop.containerName,
      mode,
      push,
      signal,
    });
  });

  server.handle(desktopWire, async (packet) => {
    const decoded = decodeWirePacket(packet);
    if (!decoded) {
      return { ok: false, error: "Invalid desktop wire packet." };
    }
    let paused = store.isPausedCached();
    if (paused === null) {
      paused = (await store.load()).takeover.paused;
    }
    const error = vncStreams.write(decoded.streamId, decoded.payload, () => {
      const live = store.isPausedCached();
      return !approvalPause.paused && (live ?? paused);
    });
    return { ok: error === null, error };
  });

  // One after the other, so that events arrive in order and a desktop gets one connection.
  let inputQueue: Promise<unknown> = Promise.resolve();
  server.handle(sendInput, (input) => {
    const epoch = approvalPause.inputEpoch();
    if (epoch === null) return { ok: false, error: PENDING_INPUT_MESSAGE };
    const sent = inputQueue.then(async () => {
      if (!approvalPause.canSend(epoch)) return { ok: false, error: PENDING_INPUT_MESSAGE };
      const paused = store.isPausedCached();
      if (paused === false) {
        return { ok: false, error: "Take control before you use the agent's desktop." };
      }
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
      if (!approvalPause.canSend(epoch)) {
        desktopInput.close(name);
        return { ok: false, error: PENDING_INPUT_MESSAGE };
      }
      const error = desktopInput.send(name, input.events);
      return { ok: error === null, error };
    });
    inputQueue = sent.catch(() => {});
    return sent;
  });

  const removeHook = server.addHook("agent.open.before", async ({ request }) => {
    if (!allowsSessionOpenCua(request)) {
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
      if (approvalPause.paused) await syncPrivatePause();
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
    for (const remove of pauseHooks) remove();
    void updateApprovalPause(() => approvalPause.reset());
    disposeStatus();
    desktopInput.close();
    vncStreams.closeAll();
    shmBridges.closeAll();
    void puller.dispose();
    void driver.dispose();
  };
}
