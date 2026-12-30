export const demos = {
  manager: "Ask Manager by voice, follow the radar ping to Terminal font size and edit a saved preference in Memory",
  vibe: "A glowing record spins against a night sky, shrinks to the footer orb and returns",
  cua: "Take control of an isolated desktop, check the cart total and hand control back",
  split: "Drag the shipping tests tab to split the checkout chat and swap the two panes",
  "quick-terminal": "Run bun test in Quick Terminal, find three shipping checks and return to two side-by-side chats",
  timeline: "A checkout chat shows a subagent review overlapping two tests, with a crosshair to inspect timings",
  ports: "A terminal shows the test exit status as forward and reverse tunnels reconnect",
  upload: "Drop a CSV file into a remote terminal, see the quoted remote path and enable clipboard sync",
  roam: "Connect with tp ssh and watch a remote terminal resume a test run after reconnecting",
  graph: "Message pulses travel between agents in an orbiting galaxy",
  arena: "Two agents duel over checkout performance as a third judges their answers",
  spydr: "Launch a checkout review in Spydr, follow four parallel tasks and approve the combined result",
  triage: "Investigate a crash, review the issue, request a fix and inspect the changes before opening a pull request",
  resources: "Follow CPU and memory use by project and inspect database storage",
  reload: "Run tp reload in a terminal and continue testing in the same shell",
  themes: "The same workspace switches between Windows Vista Aero, macOS Liquid Glass and Windows XP Luna",
};

export type Demo = keyof typeof demos;

export const vibe = `<div class="vibe" data-mode="full" hidden>
  <div class="vibe-frame">
    <div class="disc">
      {{frame tpui-vibe-full | Vibe Mode with the playback controls above the record | 800px}}
      <button type="button" class="minimize" data-vibe="dock" aria-label="Minimize Vibe Mode"></button>
    </div>
    <div class="dock">
      {{frame tpui-vibe-dock | Vibe Mode minimized to the glowing orb in the footer | 800px}}
      <button type="button" class="orb" data-vibe="restore" aria-label="Restore Vibe Mode" aria-expanded="false"></button>
    </div>
    <div class="orb-menu">
      {{frame tpui-vibe-menu | The orb menu offers Restore and End Vibe Mode | 800px}}
      <button type="button" data-vibe="restore" aria-label="Restore Vibe Mode"></button>
      <button type="button" data-vibe="end" aria-label="End Vibe Mode"></button>
    </div>
    <div class="ended">{{frame tpui-vibe-end | Checkout conversation after ending Vibe Mode | 800px}}</div>
  </div>
  <button type="button" class="sound" aria-pressed="false">Sound off</button>
  <audio preload="none" loop src="assets/vibe.mp3"></audio>
</div>`;
