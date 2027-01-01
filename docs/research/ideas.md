# hexu ideas

These proposals have no scheduled release.

- **Blind model comparison:** Send one prompt/context to two models, show randomized side-by-side answers, hiding provider/model/usage metadata until vote or tie (text may still hint author); then reveal models, latency, and cost. Track wins/ties by task category, excluding failed/incomplete pairs.
- **Verified changes:** Run each candidate in an isolated Git worktree at the same base commit with build, tests, and lint; show diff, commands, exit codes, and logs. Apply only on explicit acceptance after rechecking destination drift (worktrees isolate files, not command permissions). Optional **Compare & Verify** view shows anonymized diffs/checks before voting, then applies the winner or discards both.
- **Last-known-good config:** Validate daemon configs pre-restart, keep previous config until health-checked, auto-restore once on failure, report rejected setting/error in `hexu doctor`, preserve failed edit for fixing, and exclude secrets from diagnostics.
- **Reboot-surviving agents:** Suspend a KVM VM holding daemon/agents before kernel updates (test libvirt, then smolvm); for host agents, add `hexu reboot` listing losses and stopping cleanly ([research & test plan](agent-suspend-research.md)).
- **WASM plugin support:** Add a sandboxed WebAssembly plugin host behind the [hexu-ui plugin interface](../reference/plugin-interface.md) (for example via `wasmi` or `wasmtime` and the component model) so plugins can be written in Rust, Go, Zig, C, or AssemblyScript alongside Porffor-compiled TypeScript/TSX plugins, run with capability-scoped host calls and memory/fuel limits, and ship as single cross-platform `.wasm` modules.

[Research and roadmaps](../README.md#architecture-and-research)
