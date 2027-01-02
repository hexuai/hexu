# Autoresearch

Measure committed changes against a baseline, track the best result, and explore experiments in an interactive scientific visualization dashboard.

![Autoresearch scientific dashboard showing KPI strip, optimization curve with EMA and frontier, analytical tabs, and experiment ledger](assets/screenshot-ledger.png)

1. Open **Autoresearch** in a Git workspace. Save a goal, command, extraction rule, direction, and iteration budget. For a regex, use the first capture group for the scalar. For JSON, print one JSON object with a numeric property matching the key (additional numeric properties are captured automatically as secondary metrics for Pareto tradeoff analysis).
2. Run the baseline on workspace HEAD. The benchmark command runs with the host user's permissions from a temporary detached checkout. Give it a trusted command and use commits you trust. Each benchmark has a five-minute timeout and a 1 MiB limit per output stream.
3. Ask an agent to implement one hypothesis per commit and submit each commit with `autoresearch_record`. A candidate must be a direct child of the current best commit. The agent can use `autoresearch_start` to run the configured baseline.
4. Explore the scientific dashboard:
   - **Hero KPI Strip:** Baseline, Best Achieved (with `%` and `x` improvement + inline sparkline), Keep Rate, Iterations, Eval p50/p95 timing, and Best Commit SHA.
   - **Trajectory Curve:** Plot metric over Iteration or Elapsed Wall-Clock Time, toggle Linear / Log10 Y-axis, cycle EMA smoothing, toggle Best-So-Far Frontier and Baseline reference line, with distinct Kept (filled), Reverted (hollow), and Error (cross) markers.
   - **Analytical Views:** Per-Iteration Improvement Waterfall, Pareto Tradeoff Scatter (metric vs eval duration or secondary metrics), Benchmark Duration Distribution Histogram (with p50/p95/p99 markers), and Multi-Run Overlay comparing runs in the workspace ledger.
   - **Export:** One-click export of the active chart as SVG and the experiment ledger as CSV or JSONL.
5. Read results with **Refresh** or `autoresearch_status`. Open any ledger row for its hypothesis, commit SHA, duration, and stdout/stderr tails. Use `autoresearch_ledger` with a zero-based offset to page through the current run. Stop accepting candidates with **Stop run** or `autoresearch_stop`.

Each workspace has a private append-only JSONL file in the plugin data directory. It stores configuration, run boundaries, wall-clock timestamps, secondary metrics, and iteration entries. The baseline is iteration 0. Delta is measured against the preceding best metric. A new baseline starts a fresh view and retains prior runs in the file for multi-run overlay comparisons.
