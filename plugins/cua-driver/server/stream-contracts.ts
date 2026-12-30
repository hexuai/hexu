import { defineRpc, defineSubscription } from "@getpaseo/plugin";
import { z } from "zod";

const scopeQuerySchema = z.object({
  workspaceId: z.string().min(1).optional(),
  agentId: z.string().min(1).optional(),
});

export const desktopStreamModeSchema = z.enum(["control", "preview"]);
export type DesktopStreamMode = z.infer<typeof desktopStreamModeSchema>;

export const shmEndpointSchema = z.object({
  shmPath: z.string().min(1),
  inSockPath: z.string().min(1),
  wakeSockPath: z.string().min(1),
  dmabufSockPath: z.string().min(1).optional(),
});

/**
 * Streams raw RFB/VNC server-to-client bytes from a private desktop container as binary
 * `Uint8Array` events (zero base64, zero JSON, zero per-frame subprocess spawns).
 * When running locally on Linux with a shared `/run/paseo-cua-shm` mount, `ready` also
 * advertises `shm` for true zero-copy MIT-SHM 1.2 (1,000+ FPS) framebuffer mapping.
 * Kept separate from `shared/contracts.ts` so the AOT client bundle does not pull `Uint8Array` schemas.
 */
export const streamDesktop = defineSubscription({
  name: "stream_desktop",
  input: scopeQuerySchema.extend({
    streamId: z.string().min(1).max(64),
    mode: desktopStreamModeSchema.optional(),
    preferShm: z.boolean().optional(),
  }),
  event: z.union([
    z.instanceof(Uint8Array),
    z.object({
      type: z.literal("ready"),
      containerName: z.string(),
      shm: shmEndpointSchema.optional(),
    }),
    z.object({ type: z.literal("error"), message: z.string() }),
  ]),
});

/**
 * Sends raw RFB/VNC client-to-server bytes to an open `stream_desktop` session.
 * Binary payload format: `[streamIdLen: u8][streamId: utf8][rfbBytes...]`.
 */
export const desktopWire = defineRpc({
  name: "desktop_wire",
  input: z.instanceof(Uint8Array),
  output: z.object({ ok: z.boolean(), error: z.string().nullable() }),
});
