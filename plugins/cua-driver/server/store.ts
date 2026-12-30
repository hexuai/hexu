import { randomUUID } from "node:crypto";
import { chmod, mkdir, open, readFile, rename, unlink } from "node:fs/promises";
import path from "node:path";
import { z } from "zod";
import {
  cuaConfigSchema,
  cuaTargetSchema,
  takeoverStateSchema,
  type CuaConfig,
  type CuaTarget,
  type TakeoverState,
  type TargetScope,
} from "../shared/contracts";
import { DESKTOP_IMAGE } from "../shared/setup";

export const DEFAULT_PRIVATE_DESKTOP_IMAGE = DESKTOP_IMAGE;
/** Earlier default, saved by older versions. Its registry refuses downloads. */
const REFUSED_IMAGE = "ghcr.io/trycua/cua-ubuntu:latest";

export function defaultConfig(): CuaConfig {
  return {
    defaultTarget: "off",
    localControlEnabled: false,
    permissionMode: "standard",
    cursorOverlay: true,
    cursorTheme: null,
    cursorReducedMotion: "auto",
    privateDesktopIsolation: "shared",
    privateDesktopShareWorkspace: "off",
    privateDesktopRuntime: "auto",
    privateDesktopImage: DEFAULT_PRIVATE_DESKTOP_IMAGE,
    customBinaryPath: null,
    customSocketPath: null,
  };
}

export function defaultTakeover(): TakeoverState {
  return {
    paused: false,
    pausedAt: null,
    pausedBy: null,
  };
}

export interface PersistedCuaState {
  version: 1;
  config: CuaConfig;
  workspaceTargets: Record<string, CuaTarget>;
  agentTargets: Record<string, CuaTarget>;
  takeover: TakeoverState;
}

const persistedStateSchema = z.object({
  version: z.literal(1),
  config: cuaConfigSchema.partial().default({}),
  workspaceTargets: z.record(z.string(), cuaTargetSchema).default({}),
  agentTargets: z.record(z.string(), cuaTargetSchema).default({}),
  takeover: takeoverStateSchema.partial().default({}),
});

export function defaultPersistedState(): PersistedCuaState {
  return {
    version: 1,
    config: defaultConfig(),
    workspaceTargets: {},
    agentTargets: {},
    takeover: defaultTakeover(),
  };
}

function normalizeOptionalString(value: string | null | undefined): string | null {
  if (value === null || value === undefined) return null;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

function normalizeConfigPatch(
  current: CuaConfig,
  patch: Partial<CuaConfig>,
): CuaConfig {
  const next: CuaConfig = {
    ...current,
    ...patch,
    cursorTheme:
      patch.cursorTheme !== undefined
        ? normalizeOptionalString(patch.cursorTheme)
        : current.cursorTheme,
    customBinaryPath:
      patch.customBinaryPath !== undefined
        ? normalizeOptionalString(patch.customBinaryPath)
        : current.customBinaryPath,
    customSocketPath:
      patch.customSocketPath !== undefined
        ? normalizeOptionalString(patch.customSocketPath)
        : current.customSocketPath,
    privateDesktopImage:
      patch.privateDesktopImage !== undefined
        ? normalizeOptionalString(patch.privateDesktopImage) ??
          DEFAULT_PRIVATE_DESKTOP_IMAGE
        : current.privateDesktopImage,
  };
  return cuaConfigSchema.parse(next);
}

type StateListener = (state: PersistedCuaState) => void;

export class CuaStore {
  private readonly filePath: string;
  private cached: PersistedCuaState | null = null;
  private queue: Promise<unknown> = Promise.resolve();
  private readonly listeners = new Set<StateListener>();

  constructor(private readonly dataDir: string) {
    this.filePath = path.join(dataDir, "cua-state.json");
  }

  private ordered<T>(run: () => Promise<T>): Promise<T> {
    const next = this.queue.then(run, run);
    this.queue = next.then(
      () => undefined,
      () => undefined,
    );
    return next;
  }

  subscribe(listener: StateListener): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  private emit(state: PersistedCuaState) {
    const copy = structuredClone(state);
    for (const listener of this.listeners) {
      try {
        listener(copy);
      } catch (error) {
        console.error("CUA store listener error:", error);
      }
    }
  }

  /** Fast synchronous check when state is already loaded in memory; null before first load. */
  isPausedCached(): boolean | null {
    return this.cached ? this.cached.takeover.paused : null;
  }

  async load(): Promise<PersistedCuaState> {
    if (this.cached) return structuredClone(this.cached);
    return this.ordered(async () => {
      if (this.cached) return structuredClone(this.cached);
      const loaded = await this.readFromDisk();
      this.cached = loaded;
      return structuredClone(loaded);
    });
  }

  private async readFromDisk(): Promise<PersistedCuaState> {
    let raw: string;
    try {
      raw = await readFile(this.filePath, "utf8");
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === "ENOENT") {
        return defaultPersistedState();
      }
      throw error;
    }
    let parsed: z.infer<typeof persistedStateSchema>;
    try {
      parsed = persistedStateSchema.parse(JSON.parse(raw));
    } catch (error) {
      const broken = `${this.filePath}.broken.${Date.now()}`;
      try {
        await rename(this.filePath, broken);
        if (process.platform !== "win32") {
          await chmod(broken, 0o600).catch(() => {});
        }
      } catch {
        // Ignore quarantine errors; fall back to defaults.
      }
      console.warn(
        `CUA store could not parse ${this.filePath}; preserved at ${broken} and fell back to defaults:`,
        error,
      );
      return defaultPersistedState();
    }
    if (parsed.config.privateDesktopImage === REFUSED_IMAGE) {
      delete parsed.config.privateDesktopImage;
    }
    return {
      version: 1,
      config: normalizeConfigPatch(defaultConfig(), parsed.config),
      workspaceTargets: { ...parsed.workspaceTargets },
      agentTargets: { ...parsed.agentTargets },
      takeover: {
        ...defaultTakeover(),
        ...parsed.takeover,
      },
    };
  }

  private async writeToDisk(state: PersistedCuaState): Promise<void> {
    await mkdir(this.dataDir, { recursive: true, mode: 0o700 });
    const temp = `${this.filePath}.${randomUUID()}.tmp`;
    const body = `${JSON.stringify(state, null, 2)}\n`;
    try {
      const handle = await open(temp, "wx", 0o600);
      try {
        await handle.writeFile(body, "utf8");
        if (process.platform !== "win32") {
          await handle.chmod(0o600).catch(() => {});
        }
        await handle.sync();
      } finally {
        await handle.close();
      }
      await rename(temp, this.filePath);
      if (process.platform !== "win32") {
        const dirHandle = await open(this.dataDir, "r").catch(() => null);
        if (dirHandle) {
          try {
            await dirHandle.sync().catch(() => {});
          } finally {
            await dirHandle.close().catch(() => {});
          }
        }
      }
    } catch (error) {
      await unlink(temp).catch(() => {});
      throw error;
    }
  }

  update(
    mutator: (draft: PersistedCuaState) => PersistedCuaState | void,
  ): Promise<PersistedCuaState> {
    return this.ordered(async () => {
      const current = this.cached
        ? structuredClone(this.cached)
        : await this.readFromDisk();
      const updated = mutator(current) ?? current;
      await this.writeToDisk(updated);
      this.cached = updated;
      this.emit(updated);
      return structuredClone(updated);
    });
  }

  setTarget(input: {
    scope: TargetScope;
    target: CuaTarget | null;
    workspaceId?: string;
    agentId?: string;
  }): Promise<PersistedCuaState> {
    return this.update((draft) => {
      if (input.scope === "global") {
        draft.config.defaultTarget = input.target ?? "off";
        return draft;
      }
      if (input.scope === "workspace") {
        if (!input.workspaceId) {
          throw new Error("workspaceId is required when setting a workspace target.");
        }
        if (input.target === null) {
          delete draft.workspaceTargets[input.workspaceId];
        } else {
          draft.workspaceTargets[input.workspaceId] = input.target;
        }
        return draft;
      }
      if (!input.agentId) {
        throw new Error("agentId is required when setting an agent target.");
      }
      if (input.target === null) {
        delete draft.agentTargets[input.agentId];
      } else {
        draft.agentTargets[input.agentId] = input.target;
      }
      return draft;
    });
  }

  setConfig(patch: Partial<CuaConfig>): Promise<PersistedCuaState> {
    return this.update((draft) => {
      draft.config = normalizeConfigPatch(draft.config, patch);
      return draft;
    });
  }

  setConfigWithDiff(
    patch: Partial<CuaConfig>,
  ): Promise<{ before: PersistedCuaState; after: PersistedCuaState }> {
    return this.ordered(async () => {
      const current = this.cached
        ? structuredClone(this.cached)
        : await this.readFromDisk();
      const before = structuredClone(current);
      const updated: PersistedCuaState = {
        ...current,
        config: normalizeConfigPatch(current.config, patch),
      };
      await this.writeToDisk(updated);
      this.cached = updated;
      this.emit(updated);
      return { before, after: structuredClone(updated) };
    });
  }

  setTakeover(
    paused: boolean,
    actor: string | null = null,
    now: () => string = () => new Date().toISOString(),
  ): Promise<PersistedCuaState> {
    return this.update((draft) => {
      draft.takeover = paused
        ? { paused: true, pausedAt: now(), pausedBy: actor }
        : { paused: false, pausedAt: null, pausedBy: null };
      return draft;
    });
  }
}
