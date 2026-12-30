import type { Demo } from "./scenes.ts";

type Step = {
  label: string;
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
    title: "Pinned Manager",
    summary: "Hold Cmd+Space on macOS or Alt+Space on Linux and Windows to ask for a setting by voice. Follow the radar ping. Rename the pinned chat or ask it to coordinate subagents, plugins and Sortie VMs. Edit facts or click Compress in the Memory Viewer.",
    guide: "tpui.md#manager",
    steps: [
      { label: "Dictation, radar and Memory", seconds: 17, demo: "manager" },
      { label: "Find a past chat", seconds: 5, shot: "tpui-history", gallery: true, alt: "User asks pinned Manager to find a past chat about checkout, and Manager lists two matching chats and opens both in tabs" },
      { label: "Installed plugins", seconds: 5, shot: "tpui-plugins", gallery: true, alt: "User asks pinned Manager to show installed plugins, and Manager lists four enabled plugins with descriptions" },
    ],
  },
  {
    label: "Vibe Mode",
    title: "Hear your agents work",
    summary: "Each agent gets a groove. Minimize the record to keep listening. Click the orb to restore it or right-click for more options.",
    guide: "tpui.md#vibe-mode",
    steps: [
      { label: "From vinyl to orb", seconds: 6.5, demo: "vibe" },
      { label: "Try Vibe Mode", seconds: 5, vibe: "full" },
      { label: "Minimize to the footer", seconds: 4, vibe: "dock" },
      { label: "Open the orb menu", seconds: 3, vibe: "menu" },
      { label: "Restore", seconds: 3, vibe: "restore" },
      { label: "Exit Vibe Mode", seconds: 2, vibe: "end" },
      { label: "Local dictation", seconds: 5, shot: "tpui-voice", gallery: true, alt: "Voice settings with a microphone test and the hold-to-dictate delay" },
    ],
  },
  {
    label: "Computer Use",
    title: "Watch or take over",
    summary: "Pick a live desktop in the 2×2 grid. Take control to check the total yourself, then hand it back to the agent. Check resource use on a Sortie VM.",
    guide: "tpui.md#computer-use",
    steps: [
      { label: "Take control and hand back", seconds: 8, demo: "cua" },
      { label: "Control the desktop", seconds: 5, shot: "tpui-control", alt: "Computer Use shows the isolated desktop and the Hand back button" },
      { label: "Sortie VM stats", seconds: 5, shot: "tpui-sortie", gallery: true, alt: "Live CPU, memory, disk and network charts in the Sortie tab" },
    ],
  },
  {
    label: "Chat",
    title: "Execution Timeline",
    summary: "Follow the reasoning in a checkout chat. Watch a subagent review overlap two test runs, then check their timing on the ruler. In the vertical rail, collapse a colored tab group and keep Manager pinned above it.",
    guide: "tpui.md#agents-and-changes",
    steps: [
      { label: "Inspect parallel calls", seconds: 8, demo: "timeline" },
      { label: "Vertical tabs and tab groups", seconds: 5, shot: "tpui-tabs", alt: "Manager pinned above three colored groups of tabs beside a checkout conversation" },
    ],
  },
  {
    label: "Split panes",
    title: "Unified split panes",
    summary: "Drag an agent, terminal, browser or Computer Use tab to a pane edge to split it. Drop a pane header on another pane’s center to swap them. Press Ctrl+backtick (Cmd+backtick on macOS) to toggle Quick Terminal over the split.",
    guide: "tpui.md#terminals-and-browser-tabs",
    steps: [
      { label: "Split and swap panes", seconds: 7, demo: "split" },
      { label: "Drag to split", seconds: 4, shot: "tpui-split-pane", alt: "Dragging a chat tab to the edge of the current pane" },
      { label: "Swap panes", seconds: 4, shot: "tpui-reorder-pane", alt: "Two chats side by side after swapping pane positions" },
      { label: "Quake-style Quick Terminal", seconds: 12, demo: "quick-terminal" },
      { label: "Review the checkout fix", seconds: 5, shot: "tpui-split", alt: "A checkout conversation beside the order summary in a browser and the passing tests in a terminal" },
    ],
  },
  {
    label: "Agents",
    title: "Run a team of agents",
    summary: "Split the work, trace messages and let a judge compare two answers. Each author keeps a distinct pixel portrait on the Workspace Board.",
    guide: "tpui.md#workspace-board",
    steps: [
      { label: "Agent Graph", seconds: 5, demo: "graph" },
      { label: "Agent Arena", seconds: 10, demo: "arena" },
      { label: "Spydr", seconds: 18, demo: "spydr" },
      { label: "Workspace Board", seconds: 9, demo: "board" },
      { label: "Stroll", seconds: 7, demo: "stroll" },
    ],
  },
  {
    label: "MicroVM Isolation",
    title: "Run an agent in a workspace VM",
    summary: "Opt in under Settings → Experimental. On Linux, macOS and Windows, smolvm can keep a workspace VM running between prompts. Set network and file access, CPU, memory and disk limits. Compatible machines can suspend and resume with RAM intact.",
    guide: "agent-microvms.md#keep-a-smolvm-machine",
    steps: [
      { label: "Configure, suspend and resume", seconds: 17, demo: "microvm" },
    ],
  },
  {
    label: "Workspaces",
    title: "Manage recurring work",
    summary: "Schedules start new agents. Heartbeats return to an existing agent. When a workspace has been quiet for a week, review it in Sweep.",
    guide: "tpui.md#schedules",
    steps: [
      { label: "Schedules and heartbeats", seconds: 9, demo: "schedules" },
      { label: "Sweep idle workspaces", seconds: 8, demo: "sweep" },
    ],
  },
  {
    label: "Subscriptions",
    title: "Choose an account with room to work",
    summary: "Compare five-hour and weekly limits across accounts. See which account gets the next agent and when each quota resets.",
    guide: "tpui.md#subscriptions",
    steps: [
      { label: "Dark", seconds: 5, theme: "dark", shot: "tpui-subscriptions", alt: "Accounts with quotas, credits and a banked reset" },
      { label: "Light", seconds: 5, theme: "light", shot: "tpui-subscriptions-light", alt: "Account limits, routing priorities and reset times in the light theme" },
    ],
  },
  {
    label: "Themes",
    title: "Signature themes",
    summary: "Switch desktops without changing your workspace. Pick a look to try it here.",
    guide: "tpui.md#appearance-and-motion",
    steps: [
      { label: "Watch the themes switch", seconds: 7, demo: "themes" },
      { label: "Windows Vista Aero", seconds: 4, theme: "vista-aero", shot: "tpui-vista-aero", alt: "Sapphire glass panels over teal aurora ribbons" },
      { label: "macOS Liquid Glass", seconds: 4, theme: "liquid-glass", shot: "tpui-liquid-glass", alt: "A light frosted workspace with translucent capsule controls" },
      { label: "Windows XP Luna", seconds: 4, theme: "winxp", shot: "tpui-winxp", alt: "TPUI in Windows XP Luna with a blue title bar and green controls" },
      { label: "Windows 2000", seconds: 4, theme: "win2k", shot: "tpui-windows-2000", alt: "Square gray panels with beveled buttons and a blue title bar" },
      { label: "Light", seconds: 3, theme: "light", shot: "tpui-hero-light", alt: "Agent and diff in the light theme" },
      { label: "Dark", seconds: 3, theme: "dark", shot: "tpui-hero-dark", alt: "Agent and diff in the dark theme" },
    ],
  },
  {
    label: "Terminals",
    title: "Remote terminals",
    summary: "Watch two tunnels reconnect in the Processes tab. Check the exit code on the terminal tab. Use tp ssh with a ~/.ssh/config alias and resume after a network change. Watch a file drop that uploads the file and inserts its quoted path. Clipboard sync is opt-in.",
    guide: "tpui.md#terminals-and-browser-tabs",
    steps: [
      { label: "Port forwarding and exit codes", seconds: 7.5, demo: "ports" },
      { label: "File drop and clipboard sync", seconds: 8.5, demo: "upload" },
      { label: "tp ssh and resume", seconds: 8, demo: "roam" },
    ],
  },
  {
    label: "Resources",
    title: "Resources and cgroup limits",
    summary: "Trace a busy build to its agent. See Linux cgroup v2 caps for the daemon or each workspace, then inspect database space.",
    guide: "daemon.md#memory-and-cpu-limits",
    steps: [
      { label: "Inspect resource use", seconds: 8, demo: "resources" },
      { label: "Processes by project", seconds: 4, shot: "tpui-resources", alt: "CPU, RAM and disk activity grouped by project and agent" },
      { label: "Daemon limits", seconds: 5, shot: "tpui-daemon-limits", gallery: true, alt: "CPU and memory caps in Local daemon settings" },
      { label: "Workspace limits", seconds: 5, shot: "tpui-workspace-limits", gallery: true, alt: "A Linux control group limits memory, CPU, swap and tasks per workspace" },
      { label: "Database details", seconds: 5, shot: "tpui-database", gallery: true, alt: "Database sizes, reclaimable space and maintenance controls in Resources" },
    ],
  },
  {
    label: "Bug triage",
    title: "Automatic bug and crash triage",
    summary: "Start with a crash log or file a bug with screenshots. An agent investigates in a separate checkout. TPUI redacts reports before publishing.",
    guide: "tpui.md#bug-reports",
    steps: [
      { label: "From crash log to draft PR", seconds: 16, demo: "triage" },
      { label: "Crash log", seconds: 4, shot: "tpui-triage-crash", gallery: true, alt: "A crash report for closing the last tab with the option to investigate" },
      { label: "Reproduce and diagnose", seconds: 5, shot: "tpui-triage-cause", gallery: true, alt: "A reproduced crash, its cause and an issue draft with two private paths removed" },
      { label: "Request a fix", seconds: 4, shot: "tpui-triage-fix", gallery: true, alt: "The open issue and the prompt to write a fix in a separate checkout" },
      { label: "Review the draft PR", seconds: 5, shot: "tpui-triage-pr", gallery: true, alt: "Proposed pull request text and a change ready for review" },
    ],
  },
  {
    label: "Native speed",
    title: "Keep work running",
    summary: "Reload the daemon with tp reload while agents and terminals keep working. Explore files and tasks, then compare measured startup times.",
    guide: "performance-tpui.md#full-stack-comparison-electron-ui-vs-tpui-sortie-vm",
    steps: [
      { label: "Daemon handover", seconds: 7, demo: "reload" },
      { label: "File explorer", seconds: 7, demo: "explorer" },
      { label: "Tasks", seconds: 4, shot: "tpui-tasks", gallery: true, alt: "Tasks grouped by status from waiting to done" },
      { label: "Linux benchmarks", seconds: 7, chart: true },
    ],
  },
];
