# TurboPaseo documentation

Guides, release procedures, performance reports, research notes, and media for TPUI and the native Porffor daemon.

## Guides (`guides/`)

- [TPUI guide](guides/tpui.md) — installing, building, and using the native Rust desktop interface.
- [Native daemon guide](guides/daemon.md) — running, migrating, and configuring the Porffor daemon (`tp`).
- [Porffor port](guides/porffor-port.md) — build architecture, compiler patches, and verification notes.
- [Model usage](guides/model-usage.md) — picker rate hints, billing routes, and refresh steps.
- [CUA driver plugin](../plugins/cua-driver/README.md): installing and configuring `@trycua/cua-driver` for local or private-desktop computer use.

## Releases (`releases/`)

- [Release checklist](releases/releases.md) — release verification gates and publishing flow.

## Performance (`performance/`)

- [Performance overview and log](performance/performance.md)
- [TPUI frame times and scaling](performance/performance-tpui.md)
- [Runtime, speech, and storage measurements](performance/performance-runtime.md)
- [Benchmark artifacts](performance/benchmarks/) — raw JSON results, interactive HTML reports, flamegraphs, and picker profiles.

## Research (`research/`)

- [Porffor research](research/porffor-research.md), [roadmap](research/porffor-roadmap.md), and [upstream fixes](research/porffor-upstream.md)
- [Dictation research](research/dictation-research.md), [roadmap](research/dictation-roadmap.md), and [transcription benchmark](research/transcription-benchmark.md)
- [Picker performance](research/picker-performance.md) and [Turso vs SQLite](research/turso-vs-sqlite.md)
- [Agent suspend research](research/agent-suspend-research.md), [Paseo upstream fixes](research/upstream.md), and [ideas](research/ideas.md)

## Images (`images/`)

- [Logo](images/logo.png) — project branding.
- [Screenshots](images/screenshots/) — TPUI interface and theme screenshots.
- [Charts](images/charts/) — generated SVG performance charts and flamegraphs.
