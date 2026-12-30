import { z } from "zod";
import type { DoctorProbe, PermissionGrant, PermissionStatus } from "../shared/contracts";

export interface CuaManifest {
  binaryPath: string | null;
  binaryVersion: string | null;
  features: Record<string, boolean>;
  mcpInvocation: {
    command: string;
    args: string[];
  } | null;
  subcommandFlags: Record<string, Set<string>>;
}

const manifestSchema = z.object({
  binary_path: z.string().optional(),
  binary_version: z.string().optional(),
  features: z.record(z.string(), z.boolean()).optional(),
  mcp_invocation: z
    .object({
      command: z.string(),
      args: z.array(z.string()).default([]),
    })
    .optional(),
  subcommands: z
    .array(
      z.object({
        name: z.string(),
        args: z
          .array(
            z.object({
              name: z.string(),
            }),
          )
          .optional(),
      }),
    )
    .optional(),
});

const doctorSchema = z.object({
  ok: z.boolean(),
  build: z
    .object({
      version: z.string().optional(),
    })
    .optional(),
  probes: z
    .array(
      z.object({
        label: z.string(),
        status: z.enum(["ok", "warn", "error"]),
        message: z.string(),
        detail: z.string().optional(),
      }),
    )
    .default([]),
});

/**
 * `cua-driver` can print a telemetry notice line before its JSON payload.
 * Extract the outermost JSON object from stdout safely.
 */
export function extractJsonObject(raw: string): unknown {
  const trimmed = raw.trim();
  if (!trimmed) throw new Error("Empty JSON output");
  try {
    return JSON.parse(trimmed);
  } catch {
    // Fall through to scanning for a top-level JSON object after preamble text.
  }
  const start = trimmed.indexOf("{");
  const end = trimmed.lastIndexOf("}");
  if (start === -1 || end === -1 || end <= start) {
    throw new Error("Output does not contain a JSON object");
  }
  return JSON.parse(trimmed.slice(start, end + 1));
}

export function parseManifestOutput(stdout: string): CuaManifest {
  const parsed = manifestSchema.parse(extractJsonObject(stdout));
  const subcommandFlags: Record<string, Set<string>> = {};
  for (const sub of parsed.subcommands ?? []) {
    subcommandFlags[sub.name] = new Set((sub.args ?? []).map((a) => a.name));
  }
  return {
    binaryPath: parsed.binary_path ?? null,
    binaryVersion: parsed.binary_version ?? null,
    features: parsed.features ?? {},
    mcpInvocation: parsed.mcp_invocation
      ? {
          command: parsed.mcp_invocation.command,
          args: [...parsed.mcp_invocation.args],
        }
      : null,
    subcommandFlags,
  };
}

export function parseDoctorOutput(stdout: string): {
  ok: boolean;
  version: string | null;
  probes: DoctorProbe[];
} {
  const parsed = doctorSchema.parse(extractJsonObject(stdout));
  return {
    ok: parsed.ok,
    version: parsed.build?.version ?? null,
    probes: parsed.probes,
  };
}

function normalizeGrant(value: unknown): PermissionGrant {
  if (value === true || value === "granted" || value === "ok" || value === "allowed") {
    return "granted";
  }
  if (value === false || value === "denied" || value === "missing" || value === "not_granted") {
    return "denied";
  }
  if (value === "not-required" || value === "not_applicable") {
    return "not-required";
  }
  return "unknown";
}

export function parsePermissionsOutput(
  stdout: string | null,
  probes: readonly DoctorProbe[],
  platform: NodeJS.Platform = process.platform,
): PermissionStatus {
  const displayProbe = probes.find((p) =>
    p.label.toLowerCase().includes("display server"),
  );
  const displayServer = displayProbe?.message ?? null;

  if (platform === "darwin") {
    let accessibility: PermissionGrant = "unknown";
    let screenRecording: PermissionGrant = "unknown";
    if (stdout) {
      try {
        const raw = extractJsonObject(stdout) as Record<string, unknown>;
        const acc =
          raw.accessibility ??
          (raw.permissions as Record<string, unknown> | undefined)?.accessibility;
        const scr =
          raw.screen_recording ??
          raw.screenRecording ??
          (raw.permissions as Record<string, unknown> | undefined)?.screen_recording ??
          (raw.permissions as Record<string, unknown> | undefined)?.screenRecording;
        accessibility = normalizeGrant(
          typeof acc === "object" && acc !== null && "granted" in acc
            ? (acc as { granted: unknown }).granted
            : acc,
        );
        screenRecording = normalizeGrant(
          typeof scr === "object" && scr !== null && "granted" in scr
            ? (scr as { granted: unknown }).granted
            : scr,
        );
      } catch {
        // Keep unknown when output is unparseable.
      }
    }
    const granted = accessibility === "granted" && screenRecording === "granted";
    return {
      platform: "macos",
      accessibility,
      screenRecording,
      displayServer,
      summary: granted
        ? "Accessibility and Screen Recording granted"
        : `Accessibility: ${accessibility}, Screen Recording: ${screenRecording}`,
      actionHint: granted
        ? null
        : "Enable Accessibility and Screen Recording for Cua Driver in System Settings.",
    };
  }

  if (platform === "win32") {
    return {
      platform: "windows",
      accessibility: "not-required",
      screenRecording: "not-required",
      displayServer: displayServer ?? "Windows Desktop",
      summary: "No extra OS permission prompt required on Windows",
      actionHint: null,
    };
  }

  const x11Probe = probes.find((p) => p.label.toLowerCase().includes("x11"));
  const atspiProbe = probes.find((p) => p.label.toLowerCase().includes("at-spi"));
  const isWayland = (displayServer ?? "").toLowerCase().includes("wayland");
  const isKde = (process.env.XDG_CURRENT_DESKTOP ?? "").toLowerCase().includes("kde");
  const summaryParts = [
    displayServer ? `Display: ${displayServer}` : "Linux desktop",
    atspiProbe ? `AT-SPI: ${atspiProbe.status}` : null,
    x11Probe && x11Probe.status !== "ok" ? `X11: ${x11Probe.status}` : null,
  ].filter(Boolean);
  let actionHint: string | null = null;
  if (isWayland && isKde) {
    actionHint =
      "On KDE Plasma Wayland, exact window capture needs the command: cua-driver kwin-capture on";
  } else if (x11Probe && x11Probe.status !== "ok" && isWayland) {
    actionHint =
      "Running under Wayland without full X11 access. Use its own desktop for isolated control, or see Diagnostics.";
  }

  return {
    platform: "linux",
    accessibility: "not-required",
    screenRecording: "not-required",
    displayServer,
    summary: summaryParts.join(" · "),
    actionHint,
  };
}

export function readPngDimensions(buffer: Buffer): { width: number; height: number } | null {
  // PNG signature (8 bytes) + IHDR length (4) + "IHDR" (4) + width (4 BE) + height (4 BE)
  if (buffer.length < 24) return null;
  if (
    buffer[0] !== 0x89 ||
    buffer[1] !== 0x50 ||
    buffer[2] !== 0x4e ||
    buffer[3] !== 0x47
  ) {
    return null;
  }
  const width = buffer.readUInt32BE(16);
  const height = buffer.readUInt32BE(20);
  if (width === 0 || height === 0) return null;
  return { width, height };
}
