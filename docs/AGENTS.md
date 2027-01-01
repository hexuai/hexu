# Documentation standard

Owns TurboPaseo's doc structure, tier taxonomy, writing rules, word-count budgets, and verification gates. Run `make docs-check` (`bun scripts/verify-docs.ts`) after Markdown edits.

## Structure

Each doc belongs to one tier and owns its subject; describe direct children by purpose/responsibility and link them for detail.

Classify every doc as:
- **Task guide:** ordered start-to-outcome path with outcome summary, ordered from basic use (prerequisites, safe path, verification, recovery) to maintainer detail.
- **Reference:** lookup scope, contracts, flags, limits, and current behavior without teaching sequence.

Keep substantial task guides and references in separate files, or label sections clearly when combined (e.g. [development.md](development.md)).

## Tier taxonomy: one home per fact

Each fact lives in one tier; link elsewhere.

| Tier | Owns | Excluded |
| --- | --- | --- |
| Root [AGENTS.md](../AGENTS.md) | Session-wide standing orders (1–3 lines each) linking deeper homes | Examples, long procedures, restated catalogs, duplicated prose |
| [docs/AGENTS.md](AGENTS.md) | Doc structure, tier taxonomy, writing rules, budgets, slop checklist, link gates | Product usage, architecture maps, code rules |
| [architecture.md](architecture.md) | System map: components, process/wire boundaries, rendering, plugins, placement table | Subsystem deep dives (`subsystems/`), schemas (`reference/`), recipes (`cookbook/`) |
| [development.md](development.md) | Contributor setup tutorial, repo layout, daily commands, `sortie` VMs, CI matrix | End-user install (`guides/`), release tagging (`releases/`) |
| [glossary.md](glossary.md) | Canonical domain terms (one per concept) | Implementation detail (`subsystems/`, component READMEs) |
| [guides/](README.md#getting-started) | User/operator guides (`tpui.md`, `daemon.md`, `model-usage.md`) and Porffor port docs | Internal contracts (`subsystems/`, `reference/`), review rules (`guidelines/`) |
| [subsystems/](subsystems/README.md) | Architectural reference per core subsystem | Change recipes (`cookbook/`), cross-system map (`architecture.md`) |
| [reference/](README.md#architecture-subsystems-and-references) | Interface, adapter, and parity contracts (`backends.md`, `plugin-interface.md`, `plugin-summaries.md`, `manager-website-parity.md`) | Tutorials (`guides/`), proposals (`research/`) |
| [cookbook/](cookbook/README.md) | Contributor recipes with numbered verification steps | Rationale owned by `subsystems/` or `guidelines/` |
| [guidelines/](guidelines/README.md) | Cross-feature coding/review rules by area with rationale and checks | Subsystem behavior (`subsystems/`, `reference/`, component READMEs) |
| [performance/](performance/performance.md) | Benchmark reports, measurement log, rejected variants with numbers, raw artifacts | Unmeasured claims, general rules (`guidelines/tpui-performance.md`) |
| [releases/](releases/releases.md) | Release tracks, update resolution, tagging checklists, CI verification matrix | Local dev setup (`development.md`) |
| [research/](README.md#research) | Revision-scoped audits, benchmarks, history, upstream tracking, unshipped proposals | Current shipped behavior (`guides/`, `subsystems/`, `reference/`) |
| Component READMEs (`native/**/README.md`, `plugins/*/README.md`, `examples/plugins/README.md`) | Component/plugin-scoped contracts, packaging, and local usage | Repo-wide rules, cross-component architecture |

## Writing rules

Apply to all maintained docs and comments (leave generated, third-party, and submodule files alone):

- **Current state:** present tense for shipped behavior; keep history/audits/investigations in commits, PRs, [releases/](releases/releases.md), [performance/](performance/performance.md), or [research/](README.md#research).
- **Direct prose:** name actor and action; one term per concept ([glossary.md](glossary.md)); one instruction per sentence (lists for >=3 items).
- **High density:** cut filler, status labels ("WIP", "done"), and reasoning transcripts; preserve contracts, invariants, constraints, failure modes, and non-obvious rationale.
- **Restrained emphasis:** reserve bold/alerts for behavior-changing clauses, pre-action risks, and exact UI labels.
- **Verified claims:** check commands, flags, defaults, and paths against checkout; update docs with code.
- **Unique basenames under `docs/`:** keep non-`README.md`/non-`AGENTS.md` filenames globally unique under `docs/` ([site/build.ts](../site/build.ts) resolves `doc:<name>` by basename).

## Word-count budgets

[scripts/doc-budgets.manifest.json](../scripts/doc-budgets.manifest.json) sets `{ "target", "ceiling" }` for standing docs and every maintained `AGENTS.md`. `bun scripts/verify-docs.ts` fails on over-ceiling, missing, invalid, or unbudgeted `AGENTS.md` files (`--list` prints usage).

When over ceiling:
1. **Relocate** misplaced content to its owning tier; leave a one-line link.
2. **Condense** remaining prose without dropping requirements, constraints, or verification steps.
3. **Raise** the ceiling only when required content needs space; justify the manifest diff.

## Slop checklist

Fix before finishing:
- **Duplicated rules:** keep one owning home; link elsewhere.
- **History in current-state docs:** move timelines/investigations to `research/` or `performance/performance.md`.
- **Status labels:** omit "done"/"future"/"in progress"; put proposals in `research/`.
- **Paragraph walls:** split multi-rule paragraphs into short sentences or lists.
- **Unverified commands/paths:** verify against checkout.
- **Broken or line-numbered links:** fix all targets/anchors; never use `#L` line references.

## Repository links and checks

Use relative Markdown links without line numbers for current files, and tags or PR numbers for history.

`make docs-check` (`bun scripts/verify-docs.ts`) verifies:
- All relative links and heading/`<a id>` anchors resolve across maintained Markdown files.
- No relative link uses `#L...` line numbers.
- [docs/README.md](README.md) indexes every `docs/**/*.md`, and `subsystems/`, `cookbook/`, and `guidelines/` READMEs index their children.
- Non-`README.md`/non-`AGENTS.md` filenames under `docs/` are unique.
- Budgeted docs and maintained `AGENTS.md` files stay within [scripts/doc-budgets.manifest.json](../scripts/doc-budgets.manifest.json).
