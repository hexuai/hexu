# Hexu documentation standard

Write, review, and verify Hexu documentation so users can install and operate Hexu quickly and contributors can locate authoritative architecture, contracts, and test commands without guessing.

## Table of Contents

- [Audience-first progressive hierarchy](#audience-first-progressive-hierarchy)
- [Complete-proposition prose rules](#complete-proposition-prose-rules)
- [Single owner per fact](#single-owner-per-fact)
- [Slop and hygiene checklist](#slop-and-hygiene-checklist)
- [Fact-checking against HEAD](#fact-checking-against-head)
- [Automated verification](#automated-verification)

## Audience-first progressive hierarchy

Structure every standing document so readers get what they need in the first screen and drill down only when required:

1. **Opening summary (1 to 3 sentences):** State what a user or developer can do with this component or guide. Do not open with internal identity narration or historical backstory.
2. **Table of Contents (long documents):** Add a concise top-level navigation list or Table of Contents on guides longer than roughly 120 lines so readers can jump directly to their task.
3. **User quick-start first:** Show installation, the primary command or UI entry point, and expected verification output before diving into internals.
4. **Developer architecture second:** Place process boundaries, data layouts, contracts, and build/test commands after user workflows, or move them to a dedicated `docs/architecture.md` and `docs/development.md`.
5. **Links to deeper owners:** Link to the owning repository or reference document instead of pasting its contents inline.

## Complete-proposition prose rules

Technical statements must remain unambiguous under skim reading. Every behavioral claim or operational instruction should state:

- **Actor:** Which binary, service, user action, or daemon performs the step (for example, `hexu-server`, `hexu update`, `hexu-ui`, or the user).
- **Action:** The exact command, UI path, RPC, or file mutation.
- **Timing and ordering:** Whether the step happens before startup, on reload, on next daemon start, or only after explicit confirmation.
- **Modality:** Whether behavior is default, opt-in, conditional on a feature flag, or platform-specific (`Linux`, `macOS`, `Windows`).
- **Failure mode and recovery:** What fails closed, what rolls back automatically, what can interrupt active work, and the exact recovery command.

Prefer plain, direct verbs over passive hedging. Example:
- Avoid: "Settings might be preserved during updates."
- Prefer: "`hexu update` verifies SHA-256 checksums before swapping binaries and keeps existing `~/.hexu` and `~/.hexu/server/paseo` data untouched. If a newly started `hexu-server` release fails readiness within `HEXU_START_WINDOW` (default 120 s), `hexu` restores the previous known-good release."

## Single owner per fact

Every volatile fact (CLI flags, environment variables, release asset tables, Porffor patch inventories, plugin catalogs, WASM host limits) must have one canonical document:

| Fact domain | Canonical owner |
| --- | --- |
| Organization repo map and top-level install links | [`hexuai/.github/profile/README.md`](https://github.com/hexuai/.github/blob/main/profile/README.md) |
| Cross-repo architecture, glossary, release tracks, user guides, bundled plugins | [`hexuai/hexu`](https://github.com/hexuai/hexu) (`docs/`) |
| Desktop/web CLI flags, views, shortcuts, `hexu.ui.elements@1`, Connectors, Agent Profiler, Manager coverage | [`hexuai/hexu-ui`](https://github.com/hexuai/hexu-ui) (`README.md`, `docs/`) |
| CLI subcommands, env vars, `doctor` findings, `directory-shadows`, `plugins validate`, headless mode | [`hexuai/hexu-cli`](https://github.com/hexuai/hexu-cli) (`README.md`, `docs/`) |
| Gateway listener options, warm-handover protocol, capability scopes, WASM host limits, Porffor patches | [`hexuai/hexu-server`](https://github.com/hexuai/hexu-server) (`README.md`, `docs/`) |
| Shared Rust API crates and contracts | [`hexuai/hexu-core`](https://github.com/hexuai/hexu-core) |
| Community Plugin Shop catalog and submission policy | [`hexuai/hexu-plugins`](https://github.com/hexuai/hexu-plugins) |

When another repository needs a fact owned elsewhere, state a one-line summary and link to the canonical owner. Never maintain duplicate patch tables, duplicated command catalogs, or copied policy lists across repositories.

## Slop and hygiene checklist

Before opening or merging a documentation PR, confirm zero violations of the following rules:

- **No duplicated rules or hand-restated catalogs:** Do not copy tables that are owned by another repo or generated from code (`hexu schema`, `hexu-ui --plugin-slot-schema`, `hexu-ui --help`).
- **No rotting implementation-status annotations:** Never leave labels such as "Phase 2", "WIP", "implemented!", or "TODO: done" in standing docs. Describe current `HEAD` behavior plainly and put unshipped plans in [`docs/roadmap.md`](roadmap.md).
- **No reasoning transcripts:** Standing docs describe the system and how to use it, not how an author arrived at a decision during a session.
- **No emphasis inflation:** Reserve bold text for UI labels, critical warnings, and table lead-ins. Avoid marketing filler and unsupported superlatives.
- **No line-number links in standing docs:** Link to relative files and heading anchors (`[Architecture](architecture.md#managed-host)`), never `#L123` or `#L10-L20` fragments that break on the next commit. Use release tags or pull request links for historical references.
- **Pure Hexu voice:** Zero AI attribution, zero personal filesystem paths (such as `/home/<username>`), and zero citations to unrelated third-party harness repositories.
- **Clean ASCII punctuation:** Use hyphens (`-`), colons (`:`), parentheses, or separate sentences instead of typographic em dashes (`U+2014`) or en dashes (`U+2013`).

## Fact-checking against HEAD

Verify every documented detail against the current source tree before publishing:

1. **CLI flags and defaults:** Match `--help`, `commands.json`, `server.rs`, `lib.rs`, and `installer/src/lib.rs` verbatim.
2. **Environment variables and paths:** Confirm exact variable names, precedence order, and default directories (`HEXU_HOME`, `HEXU_PREFIX`, `PASEO_HOME`, `HEXU_SERVER_DIR`).
3. **Bundled vs Plugin Shop extensions:** Only list plugins that ship inside the current release bundle as bundled. Extensions extracted to the Plugin Shop (such as `devtools` and `sortie`) must be documented under the Plugin Shop (`hexuai/hexu-plugins`), never as bundled plugins.
4. **Limits and compatibility invariants:** Verify numeric bounds (WASM memory/message/frame limits, timeout defaults, reconnect backoff) and stock Paseo interoperability directly from tests and source constants.
5. **Links and anchors:** Confirm every relative file path and `#heading-anchor` resolves cleanly.

## Automated verification

Run the zero-dependency documentation verifier from the repository root:

```sh
python3 scripts/check-docs.py
```

The script checks every tracked Markdown file outside vendored or externally mirrored directories (`vendor/`, `deps/`, `node_modules/`, `plugins/manager/`, `bundled-plugins/manager/`) for:

- Broken relative file links and missing Markdown heading anchors
- Line-number fragments (`#L123`) in Markdown links
- Disallowed typographic em dashes (`U+2014`) and en dashes (`U+2013`)
- Personal home-directory path leaks

GitHub Actions runs this check automatically via [`.github/workflows/docs-check.yml`](../.github/workflows/docs-check.yml) on pull requests and pushes to `main`.
