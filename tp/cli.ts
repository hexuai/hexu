// tp's command line: the table of commands behind parsing, `tp help` and `tp schema`, and its output
// and errors. Follows clig.dev and clispec.dev.
import { ERRORS, fail, TpError } from "./errors.ts";
import type { ErrorKind } from "./errors.ts";
import { DAEMON_SETTINGS, SETTINGS } from "./settings.ts";

export const REPO = "maci0/turbopaseo";
const DOCS = `https://github.com/${REPO}#install`;
const ISSUES = `https://github.com/${REPO}/issues`;

type Arg = {
  name: string;
  type: string;
  description: string;
  short?: string;
  required?: boolean;
  default?: string | boolean;
  enum?: string[];
};
type Type = { type: string; nullable?: boolean; enum?: string[]; fields?: Field[]; items?: Type; description?: string };
type Field = Type & { name: string };
type Effects = "read_only" | "idempotent" | "non_idempotent";
type Command = {
  name: string;
  aliases?: string[];
  description: string;
  /** Further help text. */
  notes?: string;
  examples: string[];
  effects: Effects;
  args: Arg[];
  errors: ErrorKind[];
  output:
    | { cardinality: "single" | "bounded"; fields: Field[] }
    | { cardinality: "single"; schema: Record<string, unknown> }
    | { media_type: string };
};

const RELAY: Arg = { name: "--relay", type: "boolean", description: "enable relay pairing without prompting" };
const HOME: Arg = { name: "--home", type: "path", description: "daemon home (defaults to PASEO_HOME or ~/.paseo)" };
const HOST_ARG: Arg = { name: "--host", type: "string", description: "Paseo daemon endpoint (ws://, wss://, host:port, or unix socket)" };
const WORKSPACE: Arg = { name: "--workspace", type: "string", description: "filter or target a workspace ID" };
const LABEL: Arg = { name: "--label", type: "string", description: "human-readable label/name for the terminal" };
const CWD_ARG: Arg = { name: "--cwd", type: "path", description: "working directory for the terminal command" };
const TIMEOUT_SEC: Arg = { name: "--timeout", type: "number", description: "maximum seconds to wait before timing out" };
const RAW: Arg = { name: "--raw", type: "boolean", description: "preserve raw ANSI escape sequences in output" };
const LITERAL: Arg = { name: "--literal", type: "boolean", description: "send text literally without expanding key tokens" };
const ORPHANS: Arg = { name: "--orphans", type: "boolean", description: "target orphaned detached terminal sessions" };
const EVENT_TYPE: Arg = { name: "--type", type: "string", description: "comma-separated event type, category, or glob filters" };
const AGENT_ARG: Arg = { name: "--agent", type: "string", description: "filter events by agent ID or prefix" };
const CAPTURE_LINES: Arg = { name: "--lines", short: "-n", type: "integer", description: "number of trailing lines to capture" };
const FORCE: Arg = { name: "--force", type: "boolean", description: "allow stopping a daemon from another installation" };
const FOLLOW: Arg = { name: "--follow", short: "-f", type: "boolean", description: "keep reading new log output" };
const LINES: Arg = { name: "--lines", short: "-n", type: "integer", default: "100", description: "number of recent lines" };
const DRY_RUN: Arg = { name: "--dry-run", type: "boolean", description: "preview eligible releases" };
const CHECK: Arg = { name: "--check", type: "boolean", description: "check for available updates without installing" };
const UPDATE_APPLY: Arg = {
  name: "--apply",
  type: "boolean",
  description: "switch a running local daemon to the updated release (can interrupt active agents)",
};
const ONLY: Arg = {
  name: "--only",
  type: "string",
  enum: ["tp", "paseo-tp", "tpui", "daemon", "ui"],
  description: "update only one component (daemon aliases paseo-tp; ui aliases tpui)",
};
const ONLY_FLAGS: Arg[] = [
  { name: "--only-tp", type: "boolean", description: "update only tp" },
  { name: "--only-ui", type: "boolean", description: "update only tpui" },
  { name: "--only-daemon", type: "boolean", description: "update only paseo-tp" },
];
const APPIMAGE: Arg = {
  name: "--appimage",
  type: "boolean",
  description: "use the Linux x64 AppImage instead of the raw tpui binary",
};
const MIGRATE_DRY_RUN: Arg = { name: "--dry-run", type: "boolean", description: "inspect and show planned fixes without prompting or changing files" };
const FIX: Arg = { name: "--fix", type: "boolean", description: "apply safe, reversible fixes for user-owned conflicts" };
const APPLY: Arg = { name: "--apply", type: "boolean", description: "same as --fix" };
const YES: Arg = { name: "--yes", short: "-y", type: "boolean", description: "apply fixes without asking for confirmation" };
const INCLUDE_DAEMON: Arg = {
  name: "--include-daemon",
  type: "boolean",
  description: "also switch a running daemon or restart an updated user service (interrupts active agents)",
};
const INSTALL_SERVICE: Arg = {
  name: "--install-service",
  type: "boolean",
  description: "create and enable paseo.service in the user systemd directory when no Paseo user service exists (Linux)",
};
const SSH_LIST: Arg = {
  name: "--list",
  type: "boolean",
  description: "list Host aliases parsed from ~/.ssh/config (skipping wildcards)",
};
const SSH_BOOTSTRAP: Arg = {
  name: "--bootstrap",
  type: "boolean",
  description: "install and/or start paseo-tp on the remote host via SSH if missing or stopped",
};
const SSH_PORT: Arg = {
  name: "--port",
  type: "integer",
  description: "local port for the SSH tunnel (defaults to a deterministic port per host)",
};
const SSH_REMOTE_PORT: Arg = {
  name: "--remote-port",
  type: "integer",
  description: "remote paseo-tp listen port (auto-detected from remote daemon config by default)",
};
const SSH_NO_OPEN: Arg = {
  name: "--no-open",
  type: "boolean",
  description: "set up the tunnel and register the host without launching tpui",
};
const SSH_CONFIG: Arg = {
  name: "--config",
  type: "path",
  description: "SSH config file to read instead of ~/.ssh/config",
};
const GLOBAL: Arg[] = [
  {
    name: "--output",
    short: "-o",
    type: "string",
    enum: ["auto", "text", "json"],
    default: "auto",
    description: "output format; auto is text in a terminal and JSON otherwise",
  },
  { name: "--json", type: "boolean", default: false, description: "same as --output json" },
  { name: "--quiet", short: "-q", type: "boolean", default: false, description: "no progress and hints" },
  { name: "--help", short: "-h", type: "boolean", default: false, description: "show help" },
  { name: "--version", type: "boolean", default: false, description: "show the version of tp" },
];

const CHANGED: Field = { name: "changed", type: "boolean", description: "whether this run changed anything" };
const integer = (name: string, description: string): Field => ({ name, type: "integer", nullable: true, description });
const DAEMON: Field[] = [
  { name: "running", type: "boolean" },
  integer("pid", "null when stopped"),
  { name: "listen", type: "string", nullable: true, description: "address and port" },
  {
    name: "limits",
    type: "object",
    nullable: true,
    description: "limits in force, null when stopped or not on Linux; a null member is not limited",
    fields: [
      { name: "group", type: "string", nullable: true, description: "cgroup of the daemon" },
      integer("memory_bytes", "for all processes of the group together"),
      integer("memory_used_bytes", "in use by the group"),
      integer("swap_bytes", "for the group"),
      { name: "cpu_cores", type: "number", nullable: true },
      integer("tasks", "processes and threads of the group"),
      integer("process_memory_bytes", "for each process, set by ulimit"),
      integer("workspaces_active", "active per-workspace child cgroups under the daemon cgroup"),
      integer("workspaces_memory_bytes", "combined memory in use across active workspace cgroups"),
    ],
  },
];
const STATUS_DAEMON: Field[] = [
  ...DAEMON,
  { name: "status", type: "string", enum: ["healthy", "unresponsive", "not_ready", "stopped"], description: "runtime health state" },
  { name: "version", type: "string", nullable: true, description: "running daemon version" },
  { name: "executable", type: "string", nullable: true, description: "resolved path of the running daemon binary" },
  integer("worker_pid", "worker process ID when supervised"),
  integer("uptime_seconds", "daemon process uptime in seconds"),
  { name: "started_at", type: "string", nullable: true, description: "ISO-8601 UTC start timestamp" },
  integer("rss_bytes", "resident memory usage in bytes"),
  integer("swap_bytes", "swap memory usage in bytes (Linux)"),
  { name: "cpu_seconds", type: "number", nullable: true, description: "cumulative CPU time in seconds" },
  integer("threads", "OS thread count"),
  integer("open_fds", "open file descriptor count (Linux)"),
  integer("health_latency_ms", "local /api/health round-trip time in milliseconds"),
  { name: "health_error", type: "string", nullable: true, description: "reason when daemon is unresponsive" },
  { name: "server_id", type: "string", nullable: true },
  { name: "hostname", type: "string", nullable: true },
  { name: "connected", type: "string", nullable: true, description: "daemon RPC reachability" },
  { name: "relay_state", type: "string", nullable: true, description: "relay connection state when enabled" },
  integer("providers_available", "number of available agent providers"),
  integer("providers_total", "total number of configured agent providers"),
];
const SERVICE: Field[] = [
  { name: "manager", type: "string", description: "service manager (systemd or launchd)" },
  { name: "unit", type: "string", description: "service unit or plist name" },
  { name: "enabled", type: "string", nullable: true },
  { name: "active", type: "string", nullable: true },
];
const TARGET: Field[] = [{ name: "home", type: "string" }, { name: "endpoint", type: "string" }];
const RELEASE: Field[] = [
  { name: "directory", type: "string" },
  { name: "tag", type: "string", nullable: true },
  { name: "active", type: "boolean" },
  { name: "rollback", type: "boolean" },
];
const RELEASES: Field = { name: "items", type: "array", items: { type: "object", fields: RELEASE } };
const ALL_SETTING_NAMES = [...Object.keys(SETTINGS), ...Object.keys(DAEMON_SETTINGS)];
const SETTING: Field[] = [
  { name: "name", type: "string", enum: ALL_SETTING_NAMES },
  { name: "value", type: "string" },
  { name: "default", type: "string" },
  { name: "description", type: "string" },
];
const NAME: Arg = { name: "name", type: "string", required: true, enum: ALL_SETTING_NAMES, description: "setting to use" };
const PATH_BINARY: Field[] = [
  { name: "name", type: "string" },
  { name: "path", type: "string" },
  { name: "dir_index", type: "integer" },
  { name: "kind", type: "string" },
  { name: "target", type: "string", nullable: true },
  { name: "shadows_tp", type: "boolean" },
];
const MIGRATION_FINDING: Field[] = [
  { name: "id", type: "string" },
  { name: "category", type: "string" },
  { name: "severity", type: "string", enum: ["blocker", "warning", "info"] },
  { name: "summary", type: "string" },
  { name: "detail", type: "string" },
  { name: "path", type: "string", nullable: true },
  { name: "source", type: "string", nullable: true },
  { name: "fixable", type: "boolean" },
  { name: "action_id", type: "string", nullable: true },
  { name: "manual_command", type: "string", nullable: true },
];
const MIGRATION_ACTION: Field[] = [
  { name: "id", type: "string" },
  { name: "finding_id", type: "string" },
  { name: "kind", type: "string" },
  { name: "summary", type: "string" },
  { name: "path", type: "string", nullable: true },
  { name: "backup_path", type: "string", nullable: true },
  { name: "interrupts_daemon", type: "boolean" },
  { name: "reversible", type: "boolean" },
];
const MIGRATION_OUTCOME: Field[] = [
  { name: "id", type: "string" },
  { name: "summary", type: "string" },
  { name: "path", type: "string", nullable: true },
  { name: "backup_path", type: "string", nullable: true },
  { name: "detail", type: "string", nullable: true },
];
const SSH_HOST: Field[] = [
  { name: "alias", type: "string" },
  { name: "hostname", type: "string", nullable: true },
  { name: "user", type: "string", nullable: true },
  integer("port", "configured SSH port"),
  { name: "identity_file", type: "string", nullable: true },
  { name: "proxy_jump", type: "string", nullable: true },
  { name: "source", type: "string", description: "SSH config file where the alias was defined" },
];
const NETWORK: ErrorKind[] = ["not_found", "unavailable", "timeout", "checksum"];
const INSTALL: ErrorKind[] = [...NETWORK, "conflict", "io", "locked"];
const START: ErrorKind[] = ["not_found", "parse", "unsupported", "daemon", "io"];
const TERM_ROW: Field[] = [
  { name: "id", type: "string" },
  { name: "label", type: "string", nullable: true },
  { name: "name", type: "string" },
  { name: "title", type: "string", nullable: true },
  { name: "workspace_id", type: "string", nullable: true },
  { name: "cwd", type: "string" },
  { name: "status", type: "string" },
  integer("exit_code", "process exit code once finished, null while running"),
  { name: "command", type: "string", nullable: true },
  { name: "attached", type: "boolean" },
  { name: "orphaned", type: "boolean" },
  { name: "created_at", type: "string", nullable: true },
];
const EVENT_RECORD: Field[] = [
  { name: "ts", type: "string", description: "ISO-8601 UTC event timestamp" },
  { name: "type", type: "string", description: "daemon event type" },
  { name: "category", type: "string", enum: ["agent", "terminal", "workspace", "daemon", "plugin", "other"] },
  { name: "agent_id", type: "string", nullable: true },
  { name: "workspace_id", type: "string", nullable: true },
  { name: "terminal_id", type: "string", nullable: true },
  { name: "summary", type: "string" },
  { name: "payload", type: "object" },
];

export const COMMANDS: Command[] = [
  {
    name: "install",
    description: "Install the latest release, or a local build",
    notes: "Installs the native CLI as paseo-tp, seeds bundled plugins in PASEO_HOME/plugins on fresh or TurboPaseo-managed homes (leaving unmigrated existing Paseo homes untouched until you run tp migrate or tp plugins sync), and on Linux x64 and Windows x64 installs the tpui desktop client. Pass --appimage on Linux x64 to install tpui as an AppImage. A local build needs its .sha256 file beside it and is always installed, with the tpui beside it if there is one.",
    examples: ["tp install", "tp install --appimage", "tp install dist/paseo-tp-linux-x64"],
    effects: "idempotent",
    args: [{ name: "file", type: "path", description: "paseo-tp from make dist" }, APPIMAGE],
    errors: [...INSTALL, "unsupported"],
    output: {
      cardinality: "single",
      fields: [
        { name: "tag", type: "string" },
        { name: "tpui_tag", type: "string", nullable: true, description: "release tag installed for tpui when remote" },
        { name: "path", type: "string" },
        CHANGED,
      ],
    },
  },
  {
    name: "update",
    aliases: ["upgrade"],
    description: "Update tp, paseo-tp and tpui to the latest releases",
    notes: "Resolves tp (tp-v*), paseo-tp (v*-tp-*) and tpui (tpui-v*) independently. Pass --check to inspect available updates without installing, --only to update one component (ui, daemon, tp, paseo-tp, or tpui), --apply to switch a running daemon (can interrupt active agents), or --appimage on Linux x64 to use the AppImage. Run tp reload or tp restart to switch a running daemon to the installed release.",
    examples: ["tp update", "tp update --apply", "tp update --check", "tp update --only-tp", "tp update --only ui", "tp update --only daemon", "tp update --only tpui", "tp update --appimage"],
    effects: "idempotent",
    args: [CHECK, ONLY, ...ONLY_FLAGS, APPIMAGE, UPDATE_APPLY, HOME],
    errors: [...INSTALL, "unsupported", "daemon"],
    output: {
      cardinality: "single",
      fields: [
        { name: "tag", type: "string" },
        { name: "tp_tag", type: "string", nullable: true, description: "latest standalone tp release for this host" },
        { name: "tpui_tag", type: "string", nullable: true, description: "latest resolved release tag for tpui" },
        { name: "tp_version", type: "string", description: "installed CLI version with --check" },
        { name: "tp_update_available", type: "boolean", description: "CLI update available with --check" },
        { name: "paseo_update_available", type: "boolean", description: "daemon update available with --check" },
        { name: "tpui_update_available", type: "boolean", description: "desktop update available with --check" },
        { name: "update_available", type: "boolean", description: "any requested update available with --check" },
        { name: "tp_changed", type: "boolean" },
        { name: "paseo_changed", type: "boolean" },
        { name: "tpui_changed", type: "boolean" },
        { name: "daemon_applied", type: "boolean", description: "whether a running daemon was handed over to the update" },
        CHANGED,
      ],
    },
  },
  {
    name: "remove",
    description: "Delete the installed Paseo and tpui, and their links",
    notes: "~/.paseo, tp and its settings stay. A running daemon keeps running; stop it first with: tp stop",
    examples: ["tp remove"],
    effects: "idempotent",
    args: [],
    errors: ["io", "locked"],
    output: { cardinality: "single", fields: [{ name: "path", type: "string" }, CHANGED] },
  },
  {
    name: "pair",
    description: "Show the daemon pairing QR code and link",
    notes: "Anyone with the QR code or link can access the daemon. Choose either --home or --host. Use --relay only if you want to enable relay pairing.",
    examples: ["tp pair", "tp pair --relay", "tp pair --host localhost:6779 --json"],
    effects: "idempotent",
    args: [HOME, HOST_ARG, RELAY],
    errors: ["not_found", "io", "daemon"],
    output: {
      cardinality: "single",
      fields: [
        { name: "relayEnabled", type: "boolean" },
        { name: "url", type: "string" },
        { name: "qr", type: "string", nullable: true },
        { name: "connectionUri", type: "string", nullable: true },
      ],
    },
  },
  {
    name: "status",
    description: "Show what is installed, daemon uptime, health, resources and limits",
    notes: "Text output lists unavailable features when the local daemon runs Standard Paseo.",
    examples: ["tp status", "tp status --json | jq .daemon"],
    effects: "read_only",
    args: [HOME],
    errors: ["daemon", "io"],
    output: {
      cardinality: "single",
      fields: [
        { name: "tp_version", type: "string" },
        { name: "tag", type: "string", nullable: true, description: "null when Paseo is not installed" },
        { name: "version", type: "string", nullable: true, description: "installed Paseo package version" },
        { name: "path", type: "string", nullable: true },
        { name: "link", type: "string", description: "command that tp manages" },
        { name: "link_target", type: "string", nullable: true },
        { name: "tpui_tag", type: "string", nullable: true, description: "installed tpui release" },
        { name: "tpui", type: "string", nullable: true, description: "installed desktop client" },
        { name: "home", type: "string", description: "selected Paseo home directory" },
        { name: "configured_endpoint", type: "string", description: "configured daemon listen address" },
        { name: "service", type: "object", nullable: true, fields: SERVICE, description: "detected user service status" },
        { name: "daemon", type: "object", nullable: true, fields: STATUS_DAEMON },
      ],
    },
  },
  {
    name: "doctor",
    description: "Check the installation, launchers, bundled skills, selected daemon and what Computer Use needs",
    examples: ["tp doctor --home ~/.paseo-test"],
    effects: "read_only",
    args: [HOME],
    errors: ["io"],
    output: { cardinality: "single", fields: [
      ...TARGET,
      { name: "prefix", type: "string" },
      { name: "tag", type: "string", nullable: true },
      { name: "configured_endpoint", type: "string" },
      { name: "daemon", type: "object", nullable: true, fields: DAEMON },
      { name: "executable", type: "string", nullable: true },
      { name: "worker_executable", type: "string", nullable: true },
      { name: "listener", type: "string" },
      { name: "issues", type: "array", items: { type: "string" } },
      { name: "computer_use", type: "array", description: "optional; a missing item is not an issue", items: { type: "object", fields: [
        { name: "id", type: "string" },
        { name: "target", type: "string", description: "this-computer or private-desktop" },
        { name: "label", type: "string" },
        { name: "state", type: "string", description: "ok, warning, missing or blocked" },
        { name: "detail", type: "string" },
        { name: "command", type: "string", nullable: true, description: "shell command that fixes it" },
        { name: "action", type: "string", nullable: true, description: "action of the Computer Use plugin that fixes it" },
      ] } },
    ] },
  },
  {
    name: "migrate",
    description: "Audit existing Paseo installations for conflicts and offer safe fixes",
    notes: "Inspects system packages, PATH precedence, symlinks, shell configs, daemons, services, autostart entries, runtime prerequisites, plugins and home data. In a terminal, offers to apply safe, reversible fixes; non-interactive and JSON runs never prompt and apply fixes only with --fix or --apply. Creating a new systemd user service requires --install-service. Stopping or restarting a running daemon requires --include-daemon (and --yes when non-interactive).",
    examples: [
      "tp migrate",
      "tp migrate --dry-run",
      "tp migrate --fix --yes",
      "tp migrate --install-service --fix --yes",
      "tp migrate --home ~/.paseo --json",
    ],
    effects: "idempotent",
    args: [HOME, FIX, APPLY, YES, MIGRATE_DRY_RUN, INCLUDE_DAEMON, INSTALL_SERVICE],
    errors: ["io", "daemon", "conflict", "locked"],
    output: {
      cardinality: "single",
      fields: [
        { name: "prefix", type: "string" },
        { name: "home", type: "string" },
        { name: "dry_run", type: "boolean" },
        { name: "fix_requested", type: "boolean" },
        { name: "include_daemon", type: "boolean" },
        { name: "install_service", type: "boolean" },
        CHANGED,
        {
          name: "counts",
          type: "object",
          fields: [
            { name: "blockers", type: "integer" },
            { name: "warnings", type: "integer" },
            { name: "info", type: "integer" },
            { name: "fixable", type: "integer" },
          ],
        },
        { name: "path_entries", type: "array", items: { type: "object", fields: PATH_BINARY } },
        { name: "findings", type: "array", items: { type: "object", fields: MIGRATION_FINDING } },
        { name: "actions", type: "array", items: { type: "object", fields: MIGRATION_ACTION } },
        { name: "applied", type: "array", items: { type: "object", fields: MIGRATION_OUTCOME } },
        { name: "skipped", type: "array", items: { type: "object", fields: MIGRATION_OUTCOME } },
        { name: "manual_steps", type: "array", items: { type: "string" } },
      ],
    },
  },
  {
    name: "logs",
    description: "Read the selected daemon’s log file",
    notes: "With --follow, JSON output is one record per chunk.",
    examples: ["tp logs --lines 50", "tp logs --follow --home ~/.paseo-test"],
    effects: "read_only",
    args: [HOME, LINES, FOLLOW],
    errors: ["not_found", "io"],
    output: { cardinality: "single", fields: [{ name: "path", type: "string" }, { name: "text", type: "string" }] },
  },
  {
    name: "releases",
    description: "List retained Paseo releases and the rollback target",
    examples: ["tp releases"],
    effects: "read_only",
    args: [],
    errors: ["io"],
    output: { cardinality: "single", fields: [RELEASES] },
  },
  {
    name: "rollback",
    description: "Switch to a retained Paseo release",
    notes: "Defaults to the previous release. Run tp restart to switch the daemon.",
    examples: ["tp rollback", "tp rollback v0.23.0-tp-1"],
    effects: "non_idempotent",
    args: [{ name: "tag", type: "string", description: "release tag or directory from tp releases" }],
    errors: ["not_found", "conflict", "io", "locked"],
    output: { cardinality: "single", fields: [...RELEASE, CHANGED] },
  },
  {
    name: "prune",
    description: "Clean up eligible retained releases",
    notes: "Keeps the active and rollback releases and releases in use. Requires Linux process inspection when there are cleanup candidates.",
    examples: ["tp prune --dry-run", "tp prune"],
    effects: "idempotent",
    args: [DRY_RUN],
    errors: ["unsupported", "io", "locked"],
    output: { cardinality: "single", fields: [RELEASES, { name: "dry_run", type: "boolean" }, CHANGED] },
  },
  {
    name: "plugins sync",
    description: "Seed or refresh bundled Paseo plugins for the selected home",
    notes: "Copies bundled plugins from the active release into <home>/plugins and registers newly seeded ones in config.json. Existing user-installed plugins and removed bundled plugins are left untouched.",
    examples: ["tp plugins sync", "tp plugins sync --home ~/.paseo-test"],
    effects: "idempotent",
    args: [HOME],
    errors: ["not_found", "io", "locked"],
    output: {
      cardinality: "single",
      fields: [
        { name: "home", type: "string" },
        { name: "release", type: "string" },
        { name: "tag", type: "string", nullable: true },
        { name: "seeded", type: "array", items: { type: "string" } },
        { name: "updated", type: "array", items: { type: "string" } },
        { name: "unchanged", type: "array", items: { type: "string" } },
        { name: "skipped_user", type: "array", items: { type: "string" } },
        { name: "skipped_removed", type: "array", items: { type: "string" } },
        CHANGED,
      ],
    },
  },
  {
    name: "start",
    description: "Start the daemon within the limits of tp config",
    notes: "A daemon that runs already keeps its limits. The limits cover its agents, terminals and scripts too. They need Linux.",
    examples: ["tp start", "tp start --home ~/.paseo-test"],
    effects: "idempotent",
    args: [HOME],
    errors: [...START, "locked"],
    output: { cardinality: "single", fields: [...DAEMON, ...TARGET, CHANGED] },
  },
  {
    name: "stop",
    description: "Stop the daemon with its agents and terminals",
    examples: ["tp stop"],
    effects: "idempotent",
    args: [HOME, FORCE],
    errors: ["not_found", "daemon", "io", "conflict", "locked"],
    output: { cardinality: "single", fields: [...DAEMON, ...TARGET, CHANGED] },
  },
  {
    name: "reload",
    description: "Hot-reload the daemon worker into the active release without interrupting agents or terminals",
    notes: "Retains the running supervisor and cgroup limits while spawning the active release's paseo-worker. Active agent turns and terminals keep running.",
    examples: ["tp reload", "tp reload --home ~/.paseo-test"],
    effects: "non_idempotent",
    args: [HOME, FORCE],
    errors: ["not_found", "daemon", "io", "conflict", "locked"],
    output: {
      cardinality: "single",
      fields: [
        ...DAEMON,
        ...TARGET,
        integer("previous_worker_pid", "worker PID before reload"),
        integer("worker_pid", "worker PID after reload"),
        CHANGED,
      ],
    },
  },
  {
    name: "restart",
    description: "Restart the daemon on the installed release and keep terminals open",
    notes: "Replaces both supervisor and worker and applies saved resource limits. Linux and macOS daemons supporting --keep-agents preserve active turns. Windows and older daemons can interrupt them.",
    examples: ["tp restart"],
    effects: "non_idempotent",
    args: [HOME, FORCE],
    errors: [...START, "conflict", "locked"],
    output: { cardinality: "single", fields: [...DAEMON, ...TARGET, CHANGED] },
  },
  {
    name: "ssh",
    description: "Connect to a remote Paseo daemon using ~/.ssh/config without manual relay pairing",
    notes: "Delegates transport to ssh so Host aliases, User, Port, IdentityFile, ProxyJump, and the SSH agent work automatically. Checks whether paseo-tp is installed and running remotely (pass --bootstrap to install or start it), establishes a persistent local port forward, registers the endpoint in <PASEO_HOME>/hosts.json for TPUI, and optionally opens tpui. Pass --list to enumerate concrete Host aliases from ~/.ssh/config.",
    examples: [
      "tp ssh --list",
      "tp ssh --list --json",
      "tp ssh devbox",
      "tp ssh devbox --bootstrap",
      "tp ssh devbox --port 16767 --no-open --json",
    ],
    effects: "idempotent",
    args: [
      { name: "host", type: "string", description: "SSH host alias from ~/.ssh/config or user@host target" },
      SSH_LIST,
      SSH_BOOTSTRAP,
      SSH_PORT,
      SSH_REMOTE_PORT,
      SSH_NO_OPEN,
      SSH_CONFIG,
      HOME,
    ],
    errors: ["not_found", "unavailable", "daemon", "io"],
    output: {
      cardinality: "single",
      fields: [
        { name: "config_path", type: "string", nullable: true, description: "present with --list" },
        { name: "exists", type: "boolean", nullable: true, description: "present with --list" },
        { name: "hosts", type: "array", nullable: true, items: { type: "object", fields: SSH_HOST }, description: "present with --list" },
        { name: "host", type: "string", nullable: true },
        { name: "config_alias", type: "boolean", nullable: true },
        { name: "resolved_hostname", type: "string", nullable: true },
        { name: "user", type: "string", nullable: true },
        integer("ssh_port", "configured SSH port"),
        { name: "proxy_jump", type: "string", nullable: true },
        { name: "remote_installed", type: "boolean", nullable: true },
        { name: "remote_running", type: "boolean", nullable: true },
        { name: "bootstrapped", type: "boolean", nullable: true },
        { name: "tunnel_reused", type: "boolean", nullable: true },
        integer("local_port", "local forwarded port"),
        integer("remote_port", "remote daemon port"),
        { name: "ws_url", type: "string", nullable: true },
        { name: "server_id", type: "string", nullable: true },
        { name: "hosts_file", type: "string", nullable: true },
        { name: "opened_tpui", type: "boolean", nullable: true },
        { name: "changed", type: "boolean", nullable: true },
      ],
    },
  },
  {
    name: "config list",
    aliases: ["config"],
    description: "Show daemon settings",
    notes: "The path field names the launcher settings file. --home selects the daemon config for ugit, worktrees-root and workspace settings.",
    examples: ["tp config"],
    effects: "read_only",
    args: [HOME],
    errors: ["parse", "io"],
    output: {
      cardinality: "single",
      fields: [
        { name: "items", type: "array", items: { type: "object", fields: SETTING } },
        { name: "path", type: "string", description: "launcher settings file" },
      ],
    },
  },
  {
    name: "config get",
    description: "Show one setting",
    examples: ["tp config get memory"],
    effects: "read_only",
    args: [NAME, HOME],
    errors: ["parse", "io"],
    output: { cardinality: "single", fields: SETTING },
  },
  {
    name: "config set",
    description: "Change a setting",
    notes: "Launcher settings take effect when the daemon starts. Changing worktrees-root requires a daemon restart.",
    examples: ["tp config set memory 16G", "tp config set memory 50%", "tp config set cpu 50%", "tp config set swap 0"],
    effects: "idempotent",
    args: [NAME, { name: "value", type: "string", required: true, description: "see tp config for the values" }, HOME],
    errors: ["parse", "io", "daemon"],
    output: { cardinality: "single", fields: [...SETTING, CHANGED] },
  },
  {
    name: "config unset",
    description: "Return a setting to its default",
    examples: ["tp config unset memory"],
    effects: "idempotent",
    args: [NAME, HOME],
    errors: ["parse", "io", "daemon"],
    output: { cardinality: "single", fields: [...SETTING, CHANGED] },
  },
  {
    name: "term list",
    description: "List active daemon-managed terminals",
    examples: ["tp term list", "tp term list --workspace ws_123 --json"],
    effects: "read_only",
    args: [WORKSPACE, HOME, HOST_ARG],
    errors: ["unavailable", "daemon", "parse", "io"],
    output: { cardinality: "single", fields: [{ name: "items", type: "array", items: { type: "object", fields: TERM_ROW } }] },
  },
  {
    name: "term run",
    description: "Run a command in a new daemon-managed terminal",
    notes: "Persists label and exit-code metadata for tp term list and tp term wait. Omit the command to start an interactive shell.",
    examples: [
      "tp term run --label build -- cargo test",
      "tp term run --label dev --cwd /path/to/repo --json",
    ],
    effects: "non_idempotent",
    args: [
      { name: "cmd", type: "string[]", description: "command and arguments to run (omit for default shell)" },
      LABEL,
      CWD_ARG,
      WORKSPACE,
      HOME,
      HOST_ARG,
    ],
    errors: ["unavailable", "daemon", "parse", "io"],
    output: {
      cardinality: "single",
      fields: [
        { name: "id", type: "string" },
        { name: "label", type: "string", nullable: true },
        { name: "name", type: "string" },
        { name: "workspace_id", type: "string", nullable: true },
        { name: "cwd", type: "string" },
        { name: "command", type: "string", nullable: true },
        { name: "status", type: "string" },
        integer("exit_code", "null while running"),
      ],
    },
  },
  {
    name: "term wait",
    description: "Wait for a terminal command to finish and exit with its exit code",
    examples: ["tp term wait build", "tp term wait trm_abc123 --timeout 60"],
    effects: "read_only",
    args: [
      { name: "target", type: "string", required: true, description: "terminal ID, ID prefix, or label" },
      TIMEOUT_SEC,
      HOME,
      HOST_ARG,
    ],
    errors: ["not_found", "conflict", "unavailable", "timeout", "daemon", "parse", "io"],
    output: {
      cardinality: "single",
      fields: [
        { name: "id", type: "string" },
        { name: "label", type: "string", nullable: true },
        { name: "status", type: "string" },
        { name: "exit_code", type: "integer" },
      ],
    },
  },
  {
    name: "term capture",
    description: "Capture terminal screen and scrollback text to stdout",
    examples: ["tp term capture build --lines 50", "tp term capture build --raw"],
    effects: "read_only",
    args: [
      { name: "target", type: "string", required: true, description: "terminal ID, ID prefix, or label" },
      CAPTURE_LINES,
      RAW,
      HOME,
      HOST_ARG,
    ],
    errors: ["not_found", "conflict", "unavailable", "daemon", "parse", "io"],
    output: {
      cardinality: "single",
      fields: [
        { name: "id", type: "string" },
        { name: "label", type: "string", nullable: true },
        { name: "lines", type: "array", items: { type: "string" } },
        { name: "total_lines", type: "integer" },
        { name: "raw", type: "boolean" },
      ],
    },
  },
  {
    name: "term send",
    description: "Send keystrokes or text input to a running terminal",
    notes: "Recognizes standalone key tokens (Enter, Tab, Escape, BSpace, C-c, C-d, Up, Down, Left, Right) unless --literal is set.",
    examples: ["tp term send dev 'ls -la' Enter", "tp term send dev C-c"],
    effects: "non_idempotent",
    args: [
      { name: "target", type: "string", required: true, description: "terminal ID, ID prefix, or label" },
      { name: "text", type: "string[]", required: true, description: "text or key tokens to send" },
      LITERAL,
      HOME,
      HOST_ARG,
    ],
    errors: ["not_found", "conflict", "unavailable", "daemon", "parse", "io"],
    output: {
      cardinality: "single",
      fields: [
        { name: "id", type: "string" },
        { name: "label", type: "string", nullable: true },
        { name: "bytes_sent", type: "integer" },
      ],
    },
  },
  {
    name: "term attach",
    description: "Attach interactively to a persistent daemon terminal session",
    notes: "Uses raw TTY pass-through, forwards window resizes, detaches cleanly on Ctrl-], and reconnects automatically across transient disconnects or daemon restarts.",
    examples: ["tp term attach dev", "tp term attach trm_abc123"],
    effects: "non_idempotent",
    args: [
      { name: "target", type: "string", required: true, description: "terminal ID, ID prefix, or label" },
      HOME,
      HOST_ARG,
    ],
    errors: ["not_found", "conflict", "unavailable", "daemon", "parse", "io"],
    output: { media_type: "application/octet-stream" },
  },
  {
    name: "term kill",
    description: "Stop a terminal or reap orphaned detached terminal sessions",
    notes: "Pass a terminal ID/label to stop one terminal, or --orphans to reap orphaned detached sessions (preview with --dry-run).",
    examples: ["tp term kill build", "tp term kill --orphans --dry-run", "tp term kill --orphans"],
    effects: "idempotent",
    args: [
      { name: "target", type: "string", description: "terminal ID, ID prefix, or label (omit with --orphans)" },
      ORPHANS,
      DRY_RUN,
      WORKSPACE,
      HOME,
      HOST_ARG,
    ],
    errors: ["not_found", "conflict", "unavailable", "daemon", "parse", "io"],
    output: {
      cardinality: "single",
      fields: [
        { name: "id", type: "string", nullable: true },
        { name: "label", type: "string", nullable: true },
        { name: "killed", type: "boolean", nullable: true },
        { name: "orphans", type: "boolean", nullable: true },
        { name: "dry_run", type: "boolean", nullable: true },
        integer("killed_count", "number of orphaned sessions reaped"),
      ],
    },
  },
  {
    name: "events",
    description: "Stream live read-only daemon, agent, workspace, and terminal events",
    notes: "Streams timestamped lines in text mode or newline-delimited JSON with --json until interrupted (SIGINT, SIGTERM, or closed stdout).",
    examples: [
      "tp events",
      "tp events --type terminal --json",
      "tp events --agent abc123 --workspace ws_123 --json",
    ],
    effects: "read_only",
    args: [EVENT_TYPE, AGENT_ARG, WORKSPACE, HOME, HOST_ARG],
    errors: ["unavailable", "daemon", "parse", "io"],
    output: { cardinality: "bounded", fields: EVENT_RECORD },
  },
  {
    name: "schema",
    description: "Describe all commands as JSON, for scripts and agents",
    examples: ["tp schema", "tp schema config set"],
    effects: "read_only",
    args: [{ name: "command", type: "string[]", description: "only this command, or those below it" }],
    errors: [],
    output: { cardinality: "single", schema: { $ref: "https://clispec.dev/schema/v0.2.json" } },
  },
  {
    name: "help",
    description: "Show help for tp or a command",
    examples: ["tp help start"],
    effects: "read_only",
    args: [{ name: "command", type: "string[]", description: "command to explain" }],
    errors: [],
    output: { media_type: "text/plain" },
  },
];

/** A clispec v0.2 document. It also carries the keys that v0.3, not final yet, adds. */
export function schema(path: string[], version?: string): unknown {
  const wanted = path.join(" ");
  const commands = COMMANDS.filter(
    ({ name }) => wanted === "" || name === wanted || name.startsWith(`${wanted} `) || name === find(path)?.command.name,
  );
  if (commands.length === 0) unknownCommand(wanted);
  return {
    clispec: "0.2",
    name: "tp",
    version,
    description: "Installs the native Paseo of turbopaseo and runs its daemon.",
    output: { tty: "text", piped: "json" },
    command_layout: "flat",
    global_args: GLOBAL,
    commands: commands.map(({ name, aliases, description, notes, effects, args, errors, output }) => ({
      name,
      ...(aliases && { aliases }),
      description: notes === undefined ? `${description}.` : `${description}. ${notes}`,
      effects,
      mutating: effects !== "read_only",
      args,
      errors: [...errors, "usage", "internal"],
      ...("media_type" in output
        ? { output_kind: "opaque", media_type: output.media_type }
        : "schema" in output
          ? { cardinality: output.cardinality, stdout_schema: output.schema }
          : { cardinality: output.cardinality, output_fields: output.fields }),
    })),
    errors: Object.entries(ERRORS).map(([kind, error]) => ({ kind, ...error })),
  };
}

function usageOf(command: Command): string {
  const options = command.args.some(({ name }) => name.startsWith("-")) ? " [options]" : "";
  const positionals = command.args
    .filter(({ name }) => !name.startsWith("-"))
    .map(({ name, required, type }) => ` ${required ? `<${name}>` : `[${name}]`}${type.endsWith("[]") ? "..." : ""}`);
  return `tp ${command.name}${positionals.join("")}${options}`;
}

function table(rows: string[][]): string {
  const width = Math.max(...rows.map(([first]) => first.length));
  return rows.map(([first, second]) => `  ${first.padEnd(width)}  ${second}`).join("\n");
}

function optionRows(args: Arg[]): string[][] {
  return args.map(({ name, short, type, description, enum: values }) => {
    const value = type === "boolean" ? "" : values !== undefined ? ` <${values.join("|")}>` : ` <${type}>`;
    return [`${short === undefined ? "    " : `${short}, `}${name}${value}`, description];
  });
}

export function help(path: string[], prefix: string): string {
  if (path.length > 0) {
    const group = COMMANDS.filter(({ name }) => name.startsWith(`${path.join(" ")} `));
    if (group.length > 0) {
      return `COMMANDS\n${table(group.map((member) => [usageOf(member), member.description]))}\n\nHelp for one: tp help ${group[0].name}`;
    }
    const command = find(path)?.command;
    if (command === undefined) unknownCommand(path.join(" "));
    const positionals = command.args.filter(({ name }) => !name.startsWith("-"));
    const options = command.args.filter(({ name }) => name.startsWith("-"));
    return [
      `${command.description}.${command.notes === undefined ? "" : ` ${command.notes}`}`,
      `USAGE\n  ${usageOf(command)}`,
      `EXAMPLES\n${command.examples.map((example) => `  ${example}`).join("\n")}`,
      positionals.length > 0 &&
        `ARGUMENTS\n${table(positionals.map(({ name, description, enum: values }) => [name, values ? `${description}: ${values.join(", ")}` : description]))}`,
      `OPTIONS\n${table(optionRows([...options, ...GLOBAL]))}`,
      command.aliases !== undefined && `ALSO\n  ${command.aliases.map((alias) => `tp ${alias}`).join(", ")}`,
    ]
      .filter((part) => part !== false)
      .join("\n\n");
  }
  return [
    "tp installs the native Paseo of turbopaseo and runs its daemon.",
    "USAGE\n  tp <command> [options]",
    `EXAMPLES\n${table([
      ["tp install", "install the latest release"],
      ["tp start", "start the daemon"],
      ["tp config set memory 16G", "limit its memory"],
    ])}`,
    `COMMANDS\n${table(COMMANDS.map(({ name, aliases, description }) => [[name, ...(name === "update" ? (aliases ?? []) : [])].join(", "), description]))}`,
    `OPTIONS\n${table(optionRows(GLOBAL))}`,
    `ENVIRONMENT\n${table([
      ["TP_PREFIX", `where to install, now ${prefix}`],
      ["TP_DEBUG", "set to 1 for the stack trace of an error"],
    ])}`,
    `Help for a command: tp help <command>\nDocs: ${DOCS}\nIssues: ${ISSUES}`,
  ].join("\n\n");
}

/** The command that the words start with, and the words after it. */
function find(words: string[]): { command: Command; rest: string[] } | undefined {
  for (const length of [2, 1]) {
    if (words.length < length) continue;
    const name = words.slice(0, length).join(" ");
    const command = COMMANDS.find((candidate) => candidate.name === name || candidate.aliases?.includes(name));
    if (command !== undefined) return { command, rest: words.slice(length) };
  }
  return undefined;
}

function distance(a: string, b: string): number {
  let row = Array.from({ length: b.length + 1 }, (_, index) => index);
  for (let i = 1; i <= a.length; i++) {
    const next = [i];
    for (let j = 1; j <= b.length; j++) {
      next.push(Math.min(row[j] + 1, next[j - 1] + 1, row[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1)));
    }
    row = next;
  }
  return row[b.length];
}

function closest(word: string, known: string[]): string | undefined {
  const longer = known.filter((name) => word.length > 1 && name.startsWith(word));
  if (longer.length === 1) return longer[0];
  const [best] = known.map((name) => ({ name, far: distance(word, name) })).sort((a, b) => a.far - b.far);
  return best !== undefined && best.far <= Math.max(1, Math.floor(word.length / 3)) ? best.name : undefined;
}

function unknownCommand(words: string): never {
  const guess = closest(words, COMMANDS.flatMap(({ name, aliases }) => [name, ...(aliases ?? [])]));
  fail("usage", `unknown command "${words}"`, guess === undefined ? "see: tp help" : `did you mean: tp ${guess}`);
}

export type Invocation = {
  command: string;
  args: Record<string, string | undefined>;
  words: string[];
};

let format: "text" | "json" = process.stdout.isTTY ? "text" : "json";
let quiet = false;

export function outputFormat(): "text" | "json" {
  return format;
}

/** Parses arguments in any order and sets output format before any failure. */
export function parse(argv: string[]): Invocation {
  const local = [
    RELAY,
    HOME,
    HOST_ARG,
    WORKSPACE,
    LABEL,
    CWD_ARG,
    TIMEOUT_SEC,
    RAW,
    LITERAL,
    ORPHANS,
    EVENT_TYPE,
    AGENT_ARG,
    FORCE,
    FOLLOW,
    LINES,
    DRY_RUN,
    CHECK,
    ONLY,
    ...ONLY_FLAGS,
    APPIMAGE,
    FIX,
    APPLY,
    YES,
    INCLUDE_DAEMON,
    INSTALL_SERVICE,
    SSH_LIST,
    SSH_BOOTSTRAP,
    SSH_PORT,
    SSH_REMOTE_PORT,
    SSH_NO_OPEN,
    SSH_CONFIG,
  ];
  const known = [...GLOBAL, ...local];
  const findOption = (name: string) => known.find((candidate) => candidate.name === name || candidate.short === name);

  // Pre-scan output format before any parse error, stopping at `--` or child command args of `term run`.
  let preWords = 0;
  let preIsTerm = false;
  let preIsTermRun = false;
  for (let index = 0; index < argv.length; index++) {
    const arg = argv[index];
    if (arg === "--") break;
    if (preIsTermRun && preWords >= 3) break;
    if (!arg.startsWith("-") || arg === "-") {
      if (preWords === 0 && arg === "term") preIsTerm = true;
      else if (preWords === 1 && preIsTerm && arg === "run") preIsTermRun = true;
      preWords++;
      continue;
    }
    const chosen =
      arg === "--json"
        ? "json"
        : (/^(?:-o=?|--output=)(text|json)$/.exec(arg)?.[1] ??
          (["-o", "--output"].includes(arg) ? (argv[index + 1] ?? "") : ""));
    if (chosen === "text" || chosen === "json") format = chosen;
    const eq = arg.indexOf("=");
    const optName = eq < 0 ? arg : arg.slice(0, eq);
    const opt = findOption(optName);
    const missingTarget = (optName === "--home" || optName === "--host") && argv[index + 1]?.startsWith("-");
    if (opt && opt.type !== "boolean" && eq < 0 && !missingTarget) index++;
  }

  const words: string[] = [];
  const options: Record<string, string> = {};
  let onlyWords = false;
  for (let index = 0; index < argv.length; index++) {
    const arg = argv[index];
    if (onlyWords || arg === "-" || !arg.startsWith("-")) {
      words.push(arg);
      if (!onlyWords && words.length === 3 && words[0] === "term" && words[1] === "run") {
        onlyWords = true;
      }
      continue;
    }
    if (arg === "--") {
      onlyWords = true;
      continue;
    }
    const equals = arg.indexOf("=");
    let name = equals < 0 ? arg : arg.slice(0, equals);
    let value = equals < 0 ? undefined : arg.slice(equals + 1);
    if (/^-o[a-z]+$/.test(name)) [name, value] = ["-o", name.slice(2)];
    const option = findOption(name);
    if (option === undefined) {
      const guess = closest(name, known.map((candidate) => candidate.name));
      fail("usage", `unknown option ${name}`, guess === undefined ? "see: tp help" : `did you mean: ${guess}`);
    }
    if (option.type === "boolean") {
      if (value !== undefined) fail("usage", `${name} takes no value`);
      options[option.name] = "true";
      continue;
    }
    const target = name === "--home" || name === "--host";
    if (target && value === undefined && argv[index + 1]?.startsWith("-")) fail("usage", `${name} needs a value`);
    value ??= argv[++index];
    if (value === undefined || value === "" || (target && !value.trim())) fail("usage", `${name} needs a value`);
    if (option.enum !== undefined && !option.enum.includes(value)) {
      fail("usage", `${name} is ${option.enum.join(", ")}, not "${value}"`);
    }
    if (option.type === "integer" && (!/^\d+$/.test(value) || !Number.isSafeInteger(Number(value)))) {
      fail("usage", `${name} needs a nonnegative integer`);
    }
    if (option.type === "number" && (!Number.isFinite(Number(value)) || Number(value) <= 0)) {
      fail("usage", `${name} needs a positive number`);
    }
    options[option.name] = value;
  }
  quiet = options["--quiet"] === "true";
  if (options["--version"]) return { command: "version", args: {}, words: [] };
  if (words.length === 0) return { command: "help", args: {}, words: [] };
  if (options["--help"]) return { command: "help", args: {}, words: helpTopic(words) };
  const found = find(words);
  if (found === undefined) unknownCommand(words.join(" "));
  const { command, rest } = found;
  // `tp config memory`: the bare group is a command only without more words.
  if (rest.length > 0 && command.aliases?.includes(words[0]) && COMMANDS.some(({ name }) => name.startsWith(`${words[0]} `))) {
    const [group, name, value] = words;
    if (Object.hasOwn(SETTINGS, name) || Object.hasOwn(DAEMON_SETTINGS, name)) {
      fail("usage", `unknown command "${group} ${name}"`, `did you mean: tp config ${value === undefined ? `get ${name}` : `set ${name} ${value}`}`);
    }
    unknownCommand(`${group} ${name}`);
  }
  if (command.name === "help" || command.name === "schema") return { command: command.name, args: {}, words: rest };
  const args: Record<string, string | undefined> = {};
  const positionals = command.args.filter(({ name }) => !name.startsWith("-"));
  const variadicIndex = positionals.findIndex(({ type }) => type.endsWith("[]"));
  let extraWords: string[] = [];
  if (variadicIndex >= 0) {
    for (let index = 0; index < variadicIndex; index++) {
      const { name, required } = positionals[index];
      if (rest[index] === undefined && required) fail("usage", `missing <${name}>`, `usage: ${usageOf(command)}`);
      args[name] = rest[index];
    }
    extraWords = rest.slice(variadicIndex);
    const variadic = positionals[variadicIndex];
    if (variadic.required && extraWords.length === 0) {
      fail("usage", `missing <${variadic.name}>`, `usage: ${usageOf(command)}`);
    }
  } else {
    for (const [index, { name, required }] of positionals.entries()) {
      if (rest[index] === undefined && required) fail("usage", `missing <${name}>`, `usage: ${usageOf(command)}`);
      args[name] = rest[index];
    }
    if (rest.length > positionals.length) {
      fail("usage", `unexpected argument "${rest[positionals.length]}"`, `usage: ${usageOf(command)}`);
    }
  }
  for (const option of local) {
    const value = options[option.name];
    if (value !== undefined && !command.args.some((candidate) => candidate.name === option.name)) {
      fail("usage", `tp ${command.name} takes no ${option.name}`, `usage: ${usageOf(command)}`);
    }
    const key = option.name.slice(2);
    if (value !== undefined || !(key in args)) args[key] = value;
  }
  if (command.name === "pair" && args.home !== undefined && args.host !== undefined) {
    fail("usage", "choose either --home or --host");
  }
  if (command.name === "update") {
    for (const target of ["tp", "ui", "daemon"]) {
      if (args["only-" + target] !== "true") continue;
      if (args.only !== undefined) fail("usage", "choose only one update target");
      args.only = target;
    }
  }
  return { command: command.name, args, words: extraWords };
}

export function pairArgs(args: Invocation["args"], output: "text" | "json"): string[] {
  const flags = ["pair"];
  if (args.home !== undefined) flags.push("--home", args.home);
  if (args.host !== undefined) flags.push("--host", args.host);
  if (args.relay === "true") flags.push("--relay");
  if (output === "json") flags.push("--json");
  return flags;
}

/** The command in `tp start --help`, ignoring trailing arguments. */
function helpTopic(words: string[]): string[] {
  const found = find(words);
  if (found === undefined || found.command.aliases?.includes(words.join(" "))) return words;
  return found.command.name === "help" ? found.rest : found.command.name.split(" ");
}

export function checkSetting(name: string): void {
  if (Object.hasOwn(DAEMON_SETTINGS, name) || Object.hasOwn(SETTINGS, name)) return;
  const names = [...Object.keys(SETTINGS), ...Object.keys(DAEMON_SETTINGS)];
  const guess = closest(name, names);
  fail("usage", `unknown setting "${name}"`, guess === undefined ? `settings: ${names.join(", ")}` : `did you mean: ${guess}`);
}

/** Command result on stdout. */
export function result(data: unknown, text: string, newline = true): void {
  if (format === "json") console.log(JSON.stringify(data));
  else if (newline) console.log(text);
  else process.stdout.write(text);
}

/** Progress and hints, on stderr. */
export function note(text: string): void {
  if (!quiet) console.error(text);
}

/** Something that limits what the user asked for, shown with --quiet too. */
export function warn(text: string): void {
  console.error(`tp: ${text}`);
}

/** Percentages in a terminal, on one line. Undefined where nobody watches. */
export function progress(label: string, total: number): ((done: number) => void) | undefined {
  if (quiet || !process.stderr.isTTY || !(total > 0)) return undefined;
  let shown = -1;
  return (done) => {
    const percent = Math.floor((done / total) * 100);
    if (percent === shown) return;
    shown = percent;
    process.stderr.write(`\r${label} ${percent}%${done >= total ? "\n" : ""}`);
  };
}

/** Reports errors in the selected format and exits with the matching code. */
export function report(error: unknown, onUnexpected?: () => void): never {
  const known = toTpError(error);
  const { kind, message, hint } = known;
  if (kind === "internal") onUnexpected?.();
  if (process.env.TP_DEBUG && error instanceof Error) console.error(error.stack);
  if (format === "json") console.error(JSON.stringify({ error: { kind, message, ...(hint !== undefined && { hint }) } }));
  else {
    console.error(`tp: ${message}`);
    if (hint !== undefined) console.error(hint);
  }
  process.exit(ERRORS[kind].exit_code);
}

function toTpError(error: unknown): TpError {
  if (error instanceof TpError) return error;
  const message = error instanceof Error ? error.message : String(error);
  const code = (error as { code?: unknown } | undefined)?.code;
  if (code === "EACCES" || code === "EPERM") return new TpError("io", message, "check who owns the path");
  if (code === "ENOSPC") return new TpError("io", message, "free some disk space");
  if (typeof code === "string" && /^E[A-Z]+$/.test(code)) return new TpError("io", message);
  return new TpError("internal", message, `run it again with TP_DEBUG=1 and report the output: ${ISSUES}`);
}
