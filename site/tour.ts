import type { Demo } from "./scenes.ts";

type Step = {
  label: string;
  slug: string;
  seconds: number;
  theme?: string;
} & (
  | { shot: string; alt: string; gallery?: true }
  | { demo: Demo }
  | { vibe: "full" | "dock" | "menu" | "restore" | "end" }
  | { chart: true }
);

export type Chapter = {
  label: string;
  slug: string;
  title: string;
  summary: string;
  guide: string;
  steps: Step[];
};

// Add a chapter here. Screenshot names omit the docs/ directory and extension.
// Each step doubles as a manual stop, including when reduced motion is on.
export const tour: Chapter[] = [
  {
    label: "Manager",
    slug: "manager",
    title: "Pinned Manager",
    summary: "Hold Ctrl+Space to ask for a setting by voice. Follow the radar ping. Rename the pinned chat or ask it to coordinate subagents, plugins and Sortie VMs. Edit facts or click Compress in the Memory Viewer.",
    guide: "tpui.md#manager",
    steps: [
      { label: "Dictation, radar and Memory", slug: "dictation-radar-and-memory", seconds: 17, demo: "manager" },
      { label: "Find a past chat", slug: "find-a-past-chat", seconds: 12, demo: "past-chat" },
      { label: "Installed plugins", slug: "installed-plugins", seconds: 5, shot: "tpui-plugins", gallery: true, alt: "User asks pinned Manager to show installed plugins, and Manager lists four enabled plugins with descriptions" },
    ],
  },
  {
    label: "Vibe Mode",
    slug: "vibe-mode",
    title: "Hear your agents work",
    summary: "Each agent gets a groove. Minimize the record to keep listening. Click the orb to restore it or right-click for more options.",
    guide: "tpui.md#vibe-mode",
    steps: [
      { label: "From vinyl to orb", slug: "from-vinyl-to-orb", seconds: 6.5, demo: "vibe" },
      { label: "Try Vibe Mode", slug: "try-vibe-mode", seconds: 5, vibe: "full" },
      { label: "Minimize to the footer", slug: "minimize-to-the-footer", seconds: 4, vibe: "dock" },
      { label: "Open the orb menu", slug: "open-the-orb-menu", seconds: 3, vibe: "menu" },
      { label: "Restore", slug: "restore", seconds: 3, vibe: "restore" },
      { label: "Exit Vibe Mode", slug: "exit-vibe-mode", seconds: 2, vibe: "end" },
    ],
  },
  {
    label: "Local dictation",
    slug: "local-dictation",
    title: "Dictate in any chat",
    summary: "Choose a local speech model in Settings → Voice and test your microphone. Hold Space in an empty composer to dictate, or hold Ctrl+Space to speak to Manager. Vibe Mode also supports push-to-talk.",
    guide: "tpui.md#budgets-and-voice",
    steps: [
      { label: "Set up local dictation", slug: "set-up-local-dictation", seconds: 5, shot: "tpui-voice", alt: "Voice settings with a microphone test and hold-to-dictate delay" },
      { label: "Choose a local speech model", slug: "choose-a-local-speech-model", seconds: 5, shot: "tpui-dictation-models", alt: "The local transcription model picker in Voice settings" },
      { label: "Dictate into the composer", slug: "dictate-into-the-composer", seconds: 5, shot: "tpui-dictation", alt: "Live dictation displays part of a spoken checkout request above the chat composer" },
    ],
  },
  {
    label: "Computer Use",
    slug: "computer-use",
    title: "Watch or take over",
    summary: "Pick a live desktop in the 2×2 grid. Take control to check the total yourself, then hand it back to the agent. Check resource use on a Sortie VM.",
    guide: "tpui.md#computer-use",
    steps: [
      { label: "Take control and hand back", slug: "take-control-and-hand-back", seconds: 8, demo: "cua" },
      { label: "Control the desktop", slug: "control-the-desktop", seconds: 5, shot: "tpui-control", alt: "Computer Use shows the isolated desktop and the Hand back button" },
      { label: "Sortie VM stats", slug: "sortie-vm-stats", seconds: 5, shot: "tpui-sortie", gallery: true, alt: "Live CPU, memory, disk and network charts in the Sortie tab" },
    ],
  },
  {
    label: "Chat",
    slug: "chat",
    title: "Execution Timeline",
    summary: "Follow the reasoning in a checkout chat. Watch a subagent review overlap two test runs, then check their timing on the ruler. In the vertical rail, collapse a colored tab group and keep Manager pinned above it.",
    guide: "tpui.md#agents-and-changes",
    steps: [
      { label: "Inspect parallel calls", slug: "inspect-parallel-calls", seconds: 8, demo: "timeline" },
      { label: "Vertical tabs and tab groups", slug: "vertical-tabs-and-tab-groups", seconds: 14, demo: "tab-groups" },
    ],
  },
  {
    label: "Split panes",
    slug: "split-panes",
    title: "Unified split panes",
    summary: "Drag an agent, terminal, browser or Computer Use tab to a pane edge to split it. Drop a pane header on another pane’s center to swap them. Press Ctrl+backtick (Cmd+backtick on macOS) to toggle Quick Terminal over the split.",
    guide: "tpui.md#terminals-and-browser-tabs",
    steps: [
      { label: "Split and swap panes", slug: "split-and-swap-panes", seconds: 7, demo: "split" },
      { label: "Drag to split", slug: "drag-to-split", seconds: 4, shot: "tpui-split-pane", alt: "Dragging a chat tab to the edge of the current pane" },
      { label: "Swap panes", slug: "swap-panes", seconds: 4, shot: "tpui-reorder-pane", alt: "Two chats side by side after swapping pane positions" },
      { label: "Quake-style Quick Terminal", slug: "quake-style-quick-terminal", seconds: 12, demo: "quick-terminal" },
      { label: "Review the checkout fix", slug: "review-the-checkout-fix", seconds: 5, shot: "tpui-split", alt: "A checkout conversation beside the order summary in a browser and the passing tests in a terminal" },
    ],
  },
  {
    label: "Agents",
    slug: "agents",
    title: "Run a team of agents",
    summary: "Split the work, trace messages and let a judge compare two answers. Each author keeps a distinct pixel portrait on the Workspace Board.",
    guide: "tpui.md#workspace-board",
    steps: [
      { label: "Agent Graph", slug: "agent-graph", seconds: 5, demo: "graph" },
      { label: "Agent Arena", slug: "agent-arena", seconds: 10, demo: "arena" },
      { label: "Spydr", slug: "spydr", seconds: 18, demo: "spydr" },
      { label: "Workspace Board", slug: "workspace-board", seconds: 9, demo: "board" },
      { label: "Stroll", slug: "stroll", seconds: 7, demo: "stroll" },
    ],
  },
  {
    label: "MicroVM Isolation",
    slug: "microvm-isolation",
    title: "Run an agent in a workspace VM",
    summary: "Opt in under Settings → Experimental. On Linux, macOS and Windows, smolvm can keep a workspace VM running between prompts. Set network and file access, CPU, memory and disk limits. Compatible machines can suspend and resume with RAM intact.",
    guide: "agent-microvms.md#keep-a-smolvm-machine",
    steps: [
      { label: "Configure, suspend and resume", slug: "configure-suspend-and-resume", seconds: 17, demo: "microvm" },
    ],
  },
  {
    label: "Workspaces",
    slug: "workspaces",
    title: "Manage recurring work",
    summary: "Schedules start new agents. Heartbeats return to an existing agent. When a workspace has been quiet for a week, review it in Sweep.",
    guide: "tpui.md#schedules",
    steps: [
      { label: "Schedules and heartbeats", slug: "schedules-and-heartbeats", seconds: 9, demo: "schedules" },
      { label: "Sweep idle workspaces", slug: "sweep-idle-workspaces", seconds: 8, demo: "sweep" },
    ],
  },
  {
    label: "Subscriptions",
    slug: "subscriptions",
    title: "Choose an account with room to work",
    summary: "Compare five-hour and weekly limits across accounts. See which account gets the next agent and when each quota resets.",
    guide: "tpui.md#subscriptions",
    steps: [
      { label: "Dark", slug: "subscriptions-dark", seconds: 5, theme: "dark", shot: "tpui-subscriptions", alt: "Accounts with quotas, credits and a banked reset" },
      { label: "Light", slug: "subscriptions-light", seconds: 5, theme: "light", shot: "tpui-subscriptions-light", alt: "Account limits, routing priorities and reset times in the light theme" },
    ],
  },
  {
    label: "Themes",
    slug: "themes",
    title: "Signature themes",
    summary: "Switch desktops without changing your workspace. Pick a look to try it here.",
    guide: "tpui.md#appearance-and-motion",
    steps: [
      { label: "Watch the themes switch", slug: "watch-the-themes-switch", seconds: 7, demo: "themes" },
      { label: "Windows Vista Aero", slug: "windows-vista-aero", seconds: 4, theme: "vista-aero", shot: "tpui-vista-aero", alt: "Sapphire glass panels over teal aurora ribbons" },
      { label: "macOS Liquid Glass", slug: "macos-liquid-glass", seconds: 4, theme: "liquid-glass", shot: "tpui-liquid-glass", alt: "A light frosted workspace with translucent capsule controls" },
      { label: "Windows XP Luna", slug: "windows-xp-luna", seconds: 4, theme: "winxp", shot: "tpui-winxp", alt: "TPUI in Windows XP Luna with a blue title bar and green controls" },
      { label: "Windows 2000", slug: "windows-2000", seconds: 4, theme: "win2k", shot: "tpui-windows-2000", alt: "Square gray panels with beveled buttons and a blue title bar" },
      { label: "Light", slug: "light", seconds: 3, theme: "light", shot: "tpui-hero-light", alt: "Agent and diff in the light theme" },
      { label: "Dark", slug: "dark", seconds: 3, theme: "dark", shot: "tpui-hero-dark", alt: "Agent and diff in the dark theme" },
    ],
  },
  {
    label: "Terminals",
    slug: "terminals",
    title: "Remote terminals",
    summary: "Watch two tunnels reconnect in the Processes tab. Check the exit code on the terminal tab. Use tp ssh with a ~/.ssh/config alias and resume after a network change. Watch a file drop that uploads the file and inserts its quoted path. Clipboard sync is opt-in.",
    guide: "tpui.md#terminals-and-browser-tabs",
    steps: [
      { label: "Port forwarding and exit codes", slug: "port-forwarding-and-exit-codes", seconds: 7.5, demo: "ports" },
      { label: "File drop and clipboard sync", slug: "file-drop-and-clipboard-sync", seconds: 8.5, demo: "upload" },
      { label: "tp ssh and resume", slug: "tp-ssh-and-resume", seconds: 8, demo: "roam" },
    ],
  },
  {
    label: "Resources",
    slug: "resources",
    title: "Resources and cgroup limits",
    summary: "Trace a busy build to its agent. See Linux cgroup v2 caps for the daemon or each workspace, then inspect database space.",
    guide: "daemon.md#memory-and-cpu-limits",
    steps: [
      { label: "Inspect resource use", slug: "inspect-resource-use", seconds: 8, demo: "resources" },
      { label: "Processes by project", slug: "processes-by-project", seconds: 4, shot: "tpui-resources", alt: "CPU, RAM and disk activity grouped by project and agent" },
      { label: "Daemon limits", slug: "daemon-limits", seconds: 5, shot: "tpui-daemon-limits", gallery: true, alt: "CPU and memory caps in Local daemon settings" },
      { label: "Workspace limits", slug: "workspace-limits", seconds: 5, shot: "tpui-workspace-limits", gallery: true, alt: "A Linux control group limits memory, CPU, swap and tasks per workspace" },
      { label: "Database details", slug: "database-details", seconds: 5, shot: "tpui-database", gallery: true, alt: "Database sizes, reclaimable space and maintenance controls in Resources" },
    ],
  },
  {
    label: "Bug triage",
    slug: "bug-triage",
    title: "Automatic bug and crash triage",
    summary: "Start with a crash log or file a bug with screenshots. An agent investigates in a separate checkout. TPUI redacts reports before publishing.",
    guide: "tpui.md#bug-reports",
    steps: [
      { label: "From crash log to draft PR", slug: "from-crash-log-to-draft-pr", seconds: 16, demo: "triage" },
      { label: "Crash log", slug: "crash-log", seconds: 4, shot: "tpui-triage-crash", gallery: true, alt: "A crash report for closing the last tab with the option to investigate" },
      { label: "Reproduce and diagnose", slug: "reproduce-and-diagnose", seconds: 5, shot: "tpui-triage-cause", gallery: true, alt: "A reproduced crash, its cause and an issue draft with two private paths removed" },
      { label: "Request a fix", slug: "request-a-fix", seconds: 4, shot: "tpui-triage-fix", gallery: true, alt: "The open issue and the prompt to write a fix in a separate checkout" },
      { label: "Review the draft PR", slug: "review-the-draft-pr", seconds: 5, shot: "tpui-triage-pr", gallery: true, alt: "Proposed pull request text and a change ready for review" },
    ],
  },
  {
    label: "Native speed",
    slug: "native-speed",
    title: "Keep work running",
    summary: "Reload the daemon with tp reload while agents and terminals keep working. Explore files and tasks, then compare measured startup times.",
    guide: "performance-tpui.md#full-stack-comparison-electron-ui-vs-tpui-sortie-vm",
    steps: [
      { label: "Daemon handover", slug: "daemon-handover", seconds: 7, demo: "reload" },
      { label: "File explorer", slug: "file-explorer", seconds: 7, demo: "explorer" },
      { label: "Tasks", slug: "tasks", seconds: 4, shot: "tpui-tasks", gallery: true, alt: "Tasks grouped by status from waiting to done" },
      { label: "Linux benchmarks", slug: "linux-benchmarks", seconds: 7, chart: true },
    ],
  },
];
