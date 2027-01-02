import { defineRpc, defineSubscription } from "@getpaseo/plugin";
import { z } from "zod";

export const cuaTargets = [
  "off",
  "auto",
  "this-computer",
  "private-desktop",
] as const;
export const cuaTargetSchema = z.enum(cuaTargets);
export type CuaTarget = z.infer<typeof cuaTargetSchema>;

export const effectiveTargetSchema = z.enum([
  "off",
  "this-computer",
  "private-desktop",
  "unavailable",
]);
export type EffectiveTarget = z.infer<typeof effectiveTargetSchema>;

export const targetScopeSchema = z.enum(["agent", "workspace", "global"]);
export type TargetScope = z.infer<typeof targetScopeSchema>;

export const permissionModeSchema = z.enum([
  "standard",
  "bounded",
  "unrestricted",
]);
export type PermissionMode = z.infer<typeof permissionModeSchema>;

export const cursorReducedMotionSchema = z.enum(["auto", "on", "off"]);
export type CursorReducedMotion = z.infer<typeof cursorReducedMotionSchema>;

export const privateDesktopIsolationSchema = z.enum(["shared", "per-agent"]);
export type PrivateDesktopIsolation = z.infer<typeof privateDesktopIsolationSchema>;

export const privateDesktopRuntimePreferenceSchema = z.enum([
  "auto",
  "podman",
  "docker",
]);
export type PrivateDesktopRuntimePreference = z.infer<
  typeof privateDesktopRuntimePreferenceSchema
>;

export const workspaceShareModeSchema = z.enum(["off", "ro", "rw"]);
export type WorkspaceShareMode = z.infer<typeof workspaceShareModeSchema>;

export const cuaConfigSchema = z.object({
  defaultTarget: cuaTargetSchema,
  localControlEnabled: z.boolean(),
  permissionMode: permissionModeSchema,
  cursorOverlay: z.boolean(),
  cursorTheme: z.string().nullable(),
  cursorReducedMotion: cursorReducedMotionSchema,
  privateDesktopIsolation: privateDesktopIsolationSchema,
  privateDesktopShareWorkspace: workspaceShareModeSchema,
  privateDesktopRuntime: privateDesktopRuntimePreferenceSchema,
  privateDesktopImage: z.string().min(1),
  customBinaryPath: z.string().nullable(),
  customSocketPath: z.string().nullable(),
});
export type CuaConfig = z.infer<typeof cuaConfigSchema>;

export const doctorProbeSchema = z.object({
  label: z.string(),
  status: z.enum(["ok", "warn", "error"]),
  message: z.string(),
  detail: z.string().optional(),
});
export type DoctorProbe = z.infer<typeof doctorProbeSchema>;

export const permissionGrantSchema = z.enum([
  "granted",
  "denied",
  "unknown",
  "not-required",
]);
export type PermissionGrant = z.infer<typeof permissionGrantSchema>;

export const permissionStatusSchema = z.object({
  platform: z.string(),
  accessibility: permissionGrantSchema,
  screenRecording: permissionGrantSchema,
  displayServer: z.string().nullable(),
  summary: z.string(),
  actionHint: z.string().nullable(),
});
export type PermissionStatus = z.infer<typeof permissionStatusSchema>;

export const localDriverStatusSchema = z.object({
  available: z.boolean(),
  binaryPath: z.string().nullable(),
  binarySource: z.string().nullable(),
  version: z.string().nullable(),
  features: z.record(z.string(), z.boolean()),
  socketPath: z.string(),
  usingCustomSocket: z.boolean(),
  running: z.boolean(),
  managedPid: z.number().int().nullable(),
  doctorOk: z.boolean().nullable(),
  probes: z.array(doctorProbeSchema),
  permissions: permissionStatusSchema,
  lastCheckedAt: z.string().nullable(),
  error: z.string().nullable(),
});
export type LocalDriverStatus = z.infer<typeof localDriverStatusSchema>;

export const privateDesktopStateSchema = z.enum([
  "not-installed",
  "runtime-stopped",
  "image-missing",
  "stopped",
  "running",
  "error",
]);
export type PrivateDesktopState = z.infer<typeof privateDesktopStateSchema>;

/** Download of the desktop image. It stays after a failure, until the next attempt. */
export const imagePullSchema = z.object({
  active: z.boolean(),
  /** Layers that are done, of those seen so far. */
  done: z.number().int(),
  total: z.number().int(),
  line: z.string(),
  error: z.string().nullable(),
});
export type ImagePull = z.infer<typeof imagePullSchema>;

export const prerequisiteSchema = z.object({
  id: z.enum(["driver", "display", "permissions", "runtime", "image"]),
  target: z.enum(["this-computer", "private-desktop"]),
  label: z.string(),
  state: z.enum(["ok", "warning", "missing", "blocked"]),
  detail: z.string(),
  command: z.string().nullable(),
  action: z.enum(["pull_image"]).nullable(),
});

export const privateDesktopStatusSchema = z.object({
  runtime: z.enum(["podman", "docker"]).nullable(),
  runtimeAvailable: z.boolean(),
  runtimeReady: z.boolean(),
  image: z.string(),
  imageReady: z.boolean(),
  containerName: z.string(),
  state: privateDesktopStateSchema,
  isolation: privateDesktopIsolationSchema,
  workspaceShare: workspaceShareModeSchema,
  error: z.string().nullable(),
  setupHint: z.string().nullable(),
  pull: imagePullSchema.nullable().optional(),
});
export type PrivateDesktopStatus = z.infer<typeof privateDesktopStatusSchema>;

export const takeoverStateSchema = z.object({
  paused: z.boolean(),
  pausedAt: z.string().nullable(),
  pausedBy: z.string().nullable(),
});
export type TakeoverState = z.infer<typeof takeoverStateSchema>;

export const targetResolutionSchema = z.object({
  requested: cuaTargetSchema,
  source: targetScopeSchema,
  agentOverride: cuaTargetSchema.nullable(),
  workspaceDefault: cuaTargetSchema.nullable(),
  globalDefault: cuaTargetSchema,
  effective: effectiveTargetSchema,
  ready: z.boolean(),
  reason: z.string().nullable(),
});
export type TargetResolution = z.infer<typeof targetResolutionSchema>;

export const tailRemoteModeSchema = z.enum(["tailscale", "direct"]);
export type TailRemoteMode = z.infer<typeof tailRemoteModeSchema>;

export const tailRemoteStatusSchema = z.object({
  supported: z.boolean(),
  unsupportedReason: z.string().nullable().optional(),
  installed: z.boolean(),
  running: z.boolean(),
  mode: tailRemoteModeSchema.nullable().optional(),
  url: z.string().nullable().optional(),
  binaryPath: z.string().nullable().optional(),
  error: z.string().nullable().optional(),
});
export type TailRemoteStatus = z.infer<typeof tailRemoteStatusSchema>;

export const cuaStatusSchema = z.object({
  agentId: z.string().nullable(),
  workspaceId: z.string().nullable(),
  config: cuaConfigSchema,
  resolution: targetResolutionSchema,
  local: localDriverStatusSchema,
  privateDesktop: privateDesktopStatusSchema,
  takeover: takeoverStateSchema,
  hints: z.array(z.string()),
  prerequisites: z.array(prerequisiteSchema).optional(),
  tailremote: tailRemoteStatusSchema.optional(),
  updatedAt: z.string(),
});
export type CuaStatus = z.infer<typeof cuaStatusSchema>;

export const controlActions = [
  "start_local",
  "stop_local",
  "start_private",
  "stop_private",
  "reset_private",
  "pull_image",
  "take_control",
  "release_control",
  "refresh_diagnostics",
  "tailremote_refresh",
  "tailremote_start",
  "tailremote_stop",
] as const;
export const controlActionSchema = z.enum(controlActions);
export type ControlAction = z.infer<typeof controlActionSchema>;

const scopeQuerySchema = z.object({
  workspaceId: z.string().min(1).optional(),
  agentId: z.string().min(1).optional(),
});

export const watchCua = defineSubscription({
  name: "watch",
  input: scopeQuerySchema,
  event: cuaStatusSchema,
});

export const getStatus = defineRpc({
  name: "get_status",
  input: scopeQuerySchema.extend({
    refresh: z.boolean().optional(),
  }),
  output: cuaStatusSchema,
});

export const setTarget = defineRpc({
  name: "set_target",
  input: scopeQuerySchema.extend({
    scope: targetScopeSchema,
    target: cuaTargetSchema.nullable(),
  }),
  output: cuaStatusSchema,
});

export const setConfig = defineRpc({
  name: "set_config",
  input: scopeQuerySchema.extend({
    patch: cuaConfigSchema.partial(),
  }),
  output: cuaStatusSchema,
});

export const controlCua = defineRpc({
  name: "control",
  input: scopeQuerySchema.extend({
    action: controlActionSchema,
  }),
  output: z.object({
    ok: z.boolean(),
    message: z.string().nullable(),
    status: cuaStatusSchema,
  }),
});

export const capturePreview = defineRpc({
  name: "capture_preview",
  input: scopeQuerySchema.extend({
    target: z.enum(["auto", "this-computer", "private-desktop"]).optional(),
    maxDimension: z.number().int().min(160).max(2560).optional(),
    /** `hash` of the picture that the caller has. With `waitMs`, the answer waits for another one. */
    knownHash: z.string().max(128).optional(),
    waitMs: z.number().int().min(0).max(10_000).optional(),
    /** Pause between two captures while waiting. */
    intervalMs: z.number().int().min(0).max(5_000).optional(),
  }),
  output: z.object({
    ok: z.boolean(),
    target: z.enum(["this-computer", "private-desktop"]).nullable(),
    mime: z.string().nullable(),
    base64: z.string().nullable(),
    width: z.number().int().nullable(),
    height: z.number().int().nullable(),
    capturedAt: z.string().nullable(),
    error: z.string().nullable(),
    hash: z.string().optional(),
    /** The picture is still the one of `knownHash`, and `base64` is null. */
    unchanged: z.boolean().optional(),
  }),
});
export type PreviewResult = z.infer<typeof capturePreview.output>;

const coordinate = z.number().int().min(0).max(65_535);

/** One input event, with the button mask and the key numbers (X11 keysyms) of the VNC protocol. */
export const inputEventSchema = z.discriminatedUnion("type", [
  z.object({
    type: z.literal("pointer"),
    x: coordinate,
    y: coordinate,
    buttons: z.number().int().min(0).max(255),
  }),
  z.object({
    type: z.literal("key"),
    keysym: z.number().int().min(1).max(0xffff_ffff),
    down: z.boolean(),
  }),
]);
export type InputEvent = z.infer<typeof inputEventSchema>;

/** Mouse and keyboard for the agent's own desktop, while the user has control. */
export const sendInput = defineRpc({
  name: "send_input",
  input: scopeQuerySchema.extend({
    events: z.array(inputEventSchema).min(1).max(512),
  }),
  output: z.object({ ok: z.boolean(), error: z.string().nullable() }),
});

export const CUA_SUMMARY_DESCRIPTION =
  "Computer Use target, driver, private desktop, and takeover status.";

export const managerSummary = defineRpc({
  name: "manager.summary",
  permissions: ["daemon.manage"],
  input: z.object({}).default({}),
  output: z.object({
    version: z.literal(1),
    id: z.literal("cua-driver"),
    description: z.string(),
    status: z.enum(["ok", "unavailable"]),
    dataAt: z.string().nullable(),
    summary: z.record(z.string(), z.unknown()).optional(),
    warnings: z.array(z.string()).optional(),
    reason: z.string().optional(),
  }),
});
