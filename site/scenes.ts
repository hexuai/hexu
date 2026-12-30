const pointer = `<svg class="pointer" viewBox="0 0 24 28" aria-hidden="true"><path d="M2 2l19 13-9 1-5 9Z" fill="white" stroke="#101927" stroke-width="2"/></svg>`;
const wave = `<span class="wave" aria-hidden="true">${"<i></i>".repeat(15)}</span>`;
const patch = `<div class="patch"><code>src/checkout.ts<br><del>- return price + fee</del><ins>+ return price * qty</ins><ins>+   + fee</ins></code></div>`;
const receipt = `<div class="receipt">Aurora Store<strong>Checkout</strong>2 items <b>$60.00</b><span>Place order</span></div>`;
const agent = `<b>Checkout review</b><p>Check the cart total.</p>Fixed the item count.${patch}`;
const panes = `<div class="panes">
  <div>${agent}</div>
  <div><b>Chromium</b>${receipt}</div>
  <div class="shell"><b>Terminal · libghostty-vt</b><code>$ bun test<br>18 pass<br>0 fail<br>$ ▋</code></div>
  <div><b>Computer Use</b>${receipt}</div>
  ${pointer}
</div>`;

function portrait(hair: string, coat: string) {
  return `<svg viewBox="0 0 16 16" shape-rendering="crispEdges" aria-hidden="true">
    <path fill="${coat}" d="M2 16v-3h2v-2h8v2h2v3z"/>
    <path fill="#ffd2a0" d="M3 4h10v6h-2v1H9v2H7v-2H5v-1H3z"/>
    <path fill="${hair}" d="M1 5h1V3h2V1h3V0h4v2h2V1h1v3h1v4h-3V5H9V4H8v2H5V5H4v4H2V7H1z"/>
    <path fill="#1b1936" d="M5 7h2v2H5zm5 0h2v2h-2zM5 12h1v2h4v-2h1v4H5z"/>
  </svg>`;
}

const stats = [
  ["CPU", "47%", "22 22 17 23 20 6 14 8 18 25 14 10 17 7 9 19"],
  ["RAM", "3.2 GB", "26 25 23 24 20 19 19 17 15 14 14 13 10 11 10 9"],
  ["Disk", "18 GB", "23 23 23 23 20 20 20 19 19 13 13 13 13 13 12 12"],
  ["Network", "8 MB/s", "27 26 10 22 22 25 23 26 6 18 22 27 23 7 10 21"],
].map(([metric, value, samples]) => {
  const points = samples.split(" ").map((y, i) => `${i * 6},${y}`).join(" ");
  return `<div>${metric}<b>${value}</b><svg viewBox="0 0 90 32" aria-hidden="true"><polygon points="0,32 ${points} 90,32"/><polyline points="${points}"/></svg></div>`;
}).join("");

function limits(workspace: boolean) {
  return `<div class="panel limits"><b>${workspace ? "Each workspace" : "Daemon and children"} · Demo</b>
    <label>CPU <input type="range" min="5" max="100" step="5" value="${workspace ? 25 : 80}"><output></output></label>
    <label>Memory <input type="range" min="1" max="32" value="${workspace ? 4 : 16}"><output></output></label>
    <label>Disk I/O <select><option>Auto</option><option>No limit</option></select></label>
    <small>${workspace ? "CPU and memory apply per workspace. Auto throttles disk I/O across active workspaces together." : "Auto limits disk I/O under pressure. It targets the daemon group when no workspace group is populated."}</small></div>`;
}

const meters = [
  ["CPU", "72%", "41%"], ["Memory", "6 GB", "3 GB"], ["Disk I/O", "80 MB/s", "53 MB/s"],
  ["GPU", "48%", "30%"], ["VRAM", "4 GB", "2 GB"], ["Network", "8 MB/s", "3 MB/s"],
].map(([metric, project, agent]) =>
  `<div>${metric}<span>${project}</span><span>${agent}</span><i></i></div>`).join("");

export const demos = {
  manager: "Ask Manager by voice, follow the radar ping to Terminal font size and edit a saved preference in Memory",
  vibe: "A glowing record spins against a night sky, shrinks to the footer orb and returns",
  cua: "Watch two desktop previews, take control of the agent’s desktop and hand it back",
  split: "Drag a terminal tab to split an agent chat, then swap it with the browser beside Computer Use",
  timeline: "A checkout chat shows a subagent review overlapping two tests, with a crosshair to inspect timings",
  ports: "An exit code appears on the terminal tab, a forwarded site opens in Browser and the tunnels reconnect",
  upload: "Drop a CSV file into a remote terminal, see the quoted remote path and enable clipboard sync",
  roam: "Connect with tp ssh using an SSH alias, switch networks and resume the test run after sleep",
  graph: "Message pulses travel between agents in an orbiting galaxy",
  arena: "Two agents duel over checkout performance as a third judges their answers",
  themes: "The same workspace switches between Windows Vista Aero, macOS Liquid Glass and Windows XP Luna",
};

export type Demo = keyof typeof demos;

export const scenes = {
  crash: `<div class="panel sequence"><b>Crash detected · Find the cause</b>
    <p>TurboPaseo Bug Triage</p><p>One workspace per bug<br><code>~/turbopaseo-bugs</code></p>
    <p>Claude Code · Linux sandbox<br>bubblewrap + socat</p></div>`,
  diagnose: `<div class="panel sequence"><b>Agent log · Example crash</b>
    <p>Replay the last tab close</p><p>Reproduced with an empty tab list</p>
    <p>Root cause · stale selection index</p></div>`,
  issue: `<div class="panel sequence"><b>GitHub issue · Crash on tab close</b>
    <p>Steps, expected result and crash log</p><p>Fix verified · Regression test passed</p>
    <p>TPUI opens a draft PR.<br>Your working tree stays untouched.</p></div>`,
  meters: `<div class="panel meters"><b>Resources · Demo</b>
    <button type="button" aria-pressed="false" data-agent>Project / Store</button>
    <div>${meters}</div><small>Database · 24 writes/s</small></div>`,
  global: limits(false),
  workspace: limits(true),
  database: `<div class="panel database"><b>Database details · Demo</b>
    <p>paseo.db <span>640 MiB</span></p><p>Free pages <span>128 MiB</span></p>
    <small>Checkpoint the write-ahead log or confirm a full VACUUM when idle to reclaim free pages.</small>
    <button type="button" data-compact>Preview compaction</button></div>`,
  split: panes,
  reorder: panes,
  history: `<div class="panel"><b>Find my chat about checkout</b>
    <p class="target">Checkout review <span>Yesterday</span></p><p>Store launch <span>Monday</span></p></div>`,
  plugin: `<div class="panel"><b>Enable the subscriptions plugin</b><p>Settings / Plugins</p>
    <p class="target">paseo-subscriptions <span class="switch">On</span></p></div>`,
  board: `<div class="panel board"><b>Workspace Board</b><p>Pinned topics　 /　 Checkout</p>
    <div>${portrait("#e7905c", "#4d8feb")}<div><strong>Rune</strong> · Antigravity Swarm<br>Check <code>qty</code> in <strong>checkout.ts</strong>.</div></div>
    <div>${portrait("#98b8ff", "#9a65f5")}<div><strong>Nova</strong> · Threads / Tests<br>All <strong>18 tests</strong> pass.</div></div>
    <small>Write a post in Markdown</small></div>`,
  desktop: `<div class="desktop"><div>Isolated desktop <button type="button" data-takeover aria-pressed="false">Take control</button></div>
    <div>${receipt}${pointer}</div></div>`,
  stats: `<div class="panel"><b>Sortie · build-vm</b> <small>Sample session</small><div class="stats">${stats}</div></div>`,
  voice: `<div class="ask"><kbd>Space</kbd> Hold to dictate
    <div><b>Local voice · transcribe.cpp</b>${wave}<p>Run the checkout tests again.</p></div></div>`,
  reload: `<div class="panel"><b>Checkout review</b><p>Agent running <span>Terminal connected</span></p>
    <div class="shell"><code>$ tp reload<br><span>Worker 402 → 517<br>Session connected</span></code></div></div>`,
  explorer: `<div class="panel"><b>Explorer / Files</b><div class="files"><div>Tree<pre>store
 └ src
    ├ cart.ts
    └ tax.ts</pre></div><div>Folder<pre>store/src

cart.ts
tax.ts</pre></div></div></div>`,
};

const stars = Array.from({ length: 230 }, (_, i) =>
  `<circle cx="${i * 331 % 997}" cy="${i * i * 37 % 659}" r="${i % 4 === 0 ? 1.8 : 1}"/>`).join("");
const grooves = Array.from({ length: 8 }, (_, i) =>
  `<circle r="${30 + 9 * i}" stroke-dasharray="2 4 1 7 ${i + 1} 46" stroke="${["#ffba67","#77ffe5","#b1aaff"][i % 3]}"/>`).join("");

export const vibe = `<div class="vibe" data-mode="full">
  <div class="panel"><b>Checkout review</b><p>Running the checkout tests…</p>${patch}</div>
  <div class="dock">? <button type="button" data-vibe="restore" aria-label="Restore Vibe Mode" aria-expanded="false"></button> YOLO</div>
  <div class="sky"><svg viewBox="0 0 1000 660" fill="white" aria-hidden="true">${stars}</svg></div>
  <div class="record"><svg viewBox="-105 -105 210 210" fill="none" stroke-width="1.7" aria-hidden="true">${grooves}</svg></div>
  <div class="hud"><strong>Vibe Mode</strong><button type="button" data-vibe="dock">Minimize${pointer}</button>
    <span>Nova · Running tests　 Rune · Editing</span></div>
  <div class="orb-menu"><button type="button" data-vibe="restore">Restore</button><button type="button" data-vibe="end">End Vibe Mode</button></div>
  <button type="button" class="sound" aria-pressed="false">Sound off</button>
  <audio preload="none" loop src="assets/vibe.mp3"></audio>
</div>`;
