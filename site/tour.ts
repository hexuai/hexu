import type { Demo, scenes } from "./scenes.ts";

type Step = {
  label: string;
  seconds: number;
  theme?: string;
} & (
  | { shot: string; alt: string }
  | { demo: Demo }
  | { scene: keyof typeof scenes }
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
    guide: "plugins/paseo-manager/README.md#features",
    steps: [
      { label: "Dictation, radar and Memory", seconds: 8.5, demo: "manager" },
      { label: "Find a past chat", seconds: 3, scene: "history" },
      { label: "Enable a plugin", seconds: 3, scene: "plugin" },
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
      { label: "End with a fade", seconds: 2, vibe: "end" },
      { label: "Local dictation", seconds: 5, scene: "voice" },
    ],
  },
  {
    label: "Computer Use",
    title: "Watch or take over",
    summary: "Pick a live desktop in the 2×2 grid. Take control to try the checkout yourself, then hand it back to the agent. Check resource use on a Sortie VM.",
    guide: "tpui.md#computer-use",
    steps: [
      { label: "Take control and hand back", seconds: 7, demo: "cua" },
      { label: "Try the handoff", seconds: 5, scene: "desktop" },
      { label: "Sortie VM stats", seconds: 5, scene: "stats" },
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
    summary: "Drag any tab to a pane edge to split it. Drop a pane header on another pane’s center to swap them. Keep the agent, terminal, browser and Computer Use in view together.",
    guide: "tpui.md#terminals-and-browser-tabs",
    steps: [
      { label: "Split and swap panes", seconds: 7, demo: "split" },
      { label: "Drag to split", seconds: 5, scene: "split" },
      { label: "Reorder panes", seconds: 5, scene: "reorder" },
      { label: "Review the checkout fix", seconds: 5, shot: "tpui-split", alt: "Reviewing a checkout diff with the browser above a White on Black libghostty-vt terminal" },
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
      { label: "Spydr", seconds: 4, shot: "tpui-spydr", alt: "Spydr divides a store launch into tasks for workers and reviewers" },
      { label: "Workspace Board", seconds: 6, scene: "board" },
    ],
  },
  {
    label: "Subscriptions",
    title: "Choose an account with room to work",
    summary: "Compare five-hour and weekly limits across accounts. See which account gets the next agent and when each quota resets.",
    guide: "tpui.md#subscriptions",
    steps: [
      { label: "Dark", seconds: 5, theme: "dark", shot: "tpui-subscriptions", alt: "Claude and Codex accounts with model quotas, credits and a banked reset" },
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
    summary: "Open a forwarded port in the Browser, reverse a tunnel and check OSC 133 exit badges. Use tp ssh with a ~/.ssh/config alias and resume after a network change. Preview a file drop that uploads the file and inserts its quoted path. Clipboard sync is opt-in.",
    guide: "tpui.md#terminals-and-browser-tabs",
    steps: [
      { label: "Port forwarding and exit codes", seconds: 7, demo: "ports" },
      { label: "File drop and clipboard sync (preview)", seconds: 8, demo: "upload" },
      { label: "tp ssh and resume", seconds: 7.5, demo: "roam" },
    ],
  },
  {
    label: "Resources",
    title: "Resources and cgroup limits",
    summary: "Trace a busy build to its agent. Try Linux cgroup v2 caps for the daemon or each workspace, then inspect database space.",
    guide: "daemon.md#memory-and-cpu-limits",
    steps: [
      { label: "Resource meters", seconds: 6, scene: "meters" },
      { label: "Processes by project", seconds: 4, shot: "tpui-resources", alt: "CPU, RAM and disk activity grouped by project and agent" },
      { label: "Daemon limits", seconds: 5, scene: "global" },
      { label: "Workspace limits", seconds: 5, scene: "workspace" },
      { label: "Database details", seconds: 6, scene: "database" },
    ],
  },
  {
    label: "Bug triage",
    title: "Automatic bug and crash triage",
    summary: "Start with a crash log or file a bug with screenshots. An agent investigates in a separate checkout. TPUI redacts reports before publishing.",
    guide: "tpui.md#bug-reports",
    steps: [
      { label: "Isolate the crash", seconds: 6, scene: "crash" },
      { label: "Reproduce and diagnose", seconds: 5, scene: "diagnose" },
      { label: "GitHub issue and fix", seconds: 6, scene: "issue" },
      { label: "Review the draft PR", seconds: 5, shot: "tpui-bug-reports", alt: "TPUI shows the proposed pull request text and changed files for approval" },
    ],
  },
  {
    label: "Native speed",
    title: "Keep work running",
    summary: "Reload the daemon with tp reload while agents and terminals keep working. Explore files and tasks, then compare measured startup times.",
    guide: "performance-tpui.md#full-stack-comparison-electron-ui-vs-tpui-sortie-vm",
    steps: [
      { label: "Daemon handover", seconds: 5, scene: "reload" },
      { label: "Explorer views", seconds: 4, scene: "explorer" },
      { label: "Tasks", seconds: 4, shot: "tpui-tasks", alt: "Tasks grouped by status from waiting to done" },
      { label: "Linux benchmarks", seconds: 7, chart: true },
    ],
  },
];
