export type Mode = "auto" | "suspend" | "checkpoint";
export type Driver = "linux-cgroup" | "linux-criu" | "windows-win32" | "macos-posix" | "microvm" | "wsl2-criu";
export type Kind =
  | "memory"
  | "criu-image"
  | "durable-session"
  | "microvm-durable-session"
  | "microvm-guest-criu"
  | "microvm-snapshot";
export interface Capabilities {
  memory: Driver | null;
  disk: "process-image" | "session-durable";
  criu: string;
  freezer: string;
  diagnostic: string;
  engines?: {
    driver: Driver;
    mode: "memory" | "disk";
    kind: "process-image" | "session-durable";
    detail: string;
  }[];
}
export interface Entry {
  agentId: string;
  workspaceId: string | null;
  rootPid: number | null;
  treePids: number[];
  size: number;
  timestamp: string;
  mode: "suspend" | "checkpoint";
  driver: Driver;
  engine: string;
  kind: Kind;
  status: "preparing" | "frozen" | "checkpointed" | "stale" | "restoring";
  reason?: string;
}
export interface Target {
  agentId: string;
  title: string;
  treePids: number[];
  driver: Driver;
  canPause?: boolean;
  disk: Kind | null;
}
export interface Dashboard extends Capabilities {
  records: Entry[];
  active: Target[];
}
