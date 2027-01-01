# Profiling and optimizing TPUI frames

Measure, optimize, verify equivalence, and record release numbers for a TPUI hot path. Rules: [tpui-performance.md](../guidelines/tpui-performance.md); retained panes: [retained-panes.md](../subsystems/retained-panes.md).

## Prerequisites

- Rust 1.98+, Zig 0.17+ (offload multi-run builds/benches to `sortie`: [development.md](../development.md#heavy-builds-on-sortie-vms)).
- Isolated temp dirs (`XDG_CONFIG_HOME`, `XDG_STATE_HOME`, `XDG_CACHE_HOME`, `PASEO_HOME`).

## Steps

1. **Measure and rank first:** name loop, frequency, input size, and measured cost. Build `--release --features bench` and capture a baseline via `--bench-interactions --bench-json` or `--bench-scale` ([performance.md](../performance/performance.md#ui-interaction-benchmark)):

   ```sh
   cargo build --manifest-path native/tpui/Cargo.toml --locked --release --features bench
   ```

2. **Cut in priority order** (remove stages before tuning): stale/wrong output → off-screen work → per-frame values computed per item → per-frame allocs/copies → recomputed same-input results → cheaper evaluation.
3. **Test work counts and cache keys:** guard speedups with work-count tests (never time limits). For cross-frame caches, test changing each key input alone matches fresh output and prove once that each new digest/pixel/cache test fails on a planted fault.
4. **Verify exactness:** exact cuts MUST preserve `--bench-digest` on inputs taking both paths; verify draw order, batching, atlas placement, paint callbacks, and shaders via `shot` in `TPUI_SCRIPT` + `TPUI_SHOTS`. Pixel changes require user approval.
5. **Run alternating ABABAB `--release` benchmarks** (never `bench-fast` for shipping claims) on identical input, pinned CPUs, and fresh homes.
6. **Record results and rejected variants** in [performance.md](../performance/performance.md): whole-frame instructions, cycles, p50/p95/p99 CPU prep, separate GPU time, worker-thread cost (when offloading), and peak RAM (when retaining more data).

## Verify

1. `make tpui-check` passes (desktop + mobile).
2. Planted-fault check failed before restoring the fix.
3. A vs B distributions separate beyond within-build spread.
