# Hexu release notes standard

Write concise, accurate GitHub release notes across `hexuai/hexu`, `hexuai/hexu-ui`, `hexuai/hexu-cli`, `hexuai/hexu-server`, and `hexuai/hexu-core` so users and operators can immediately see what changed, whether action is required, and how to verify every downloadable artifact.

## Table of Contents

- [Required structure](#required-structure)
- [Writing rules](#writing-rules)
- [Verified checksums table](#verified-checksums-table)
- [Full changelog link](#full-changelog-link)
- [Template](#template)
- [Pre-publish checklist](#pre-publish-checklist)

## Required structure

Include only the sections that have entries for the release, in this order:

1. **One-sentence summary:** State what this release delivers and which platforms or components are included (for unified desktop `hexu-packages-v*` releases, state the matching `hexu-ui-v*` version).
2. **`## New Features`:** User-visible capabilities added since the previous release.
3. **`## Improvements`:** Performance, UX, reliability, and workflow improvements to existing features.
4. **`## Bug Fixes`:** User-visible defects fixed, stating the symptom that was resolved.
5. **`## Breaking Changes` / `## Upgrade Guide`:** Include only when a release changes defaults, drops flags, modifies wire/storage contracts, or requires manual operator steps. State exact migration and rollback commands.
6. **`## Chores`:** Optional, brief bullets for dependency bumps, pinned backend/plugin revisions, or packaging/CI changes that affect users or downstream packagers. Omit internal-only churn.
7. **`## Verification & Checksums`:** Table of every published release asset with exact byte size and SHA-256 digest matching both the `.sha256` sidecar and `SHA256SUMS`.
8. **`Full Changelog`:** Direct GitHub compare URL from the previous tag to the new tag.

## Writing rules

- **Plain, direct sentences:** Start each bullet with an active verb or clear subject and state the user-visible effect.
- **No repetitive boilerplate:** Never paste decorative theme copy, marketing slogans, or unrelated feature catalogs onto point releases.
- **Accurate platform scope:** Clearly note if an asset (such as `hexu-ui-macos.dmg` or a macOS server slice) is attached in a follow-up job or deferred. Never claim a platform binary is included until it is uploaded and verified.
- **Exact identifiers:** Use exact binary names, CLI flags, environment variables, and PR numbers (`#123`).
- **Strict hygiene:** Zero AI attribution, zero em dashes (`U+2014`) or en dashes (`U+2013`), zero personal filesystem paths, and zero references to external third-party harness repositories.

## Verified checksums table

Every release with binary or package assets must include a SHA-256 table verified against the uploaded GitHub release assets, individual `.sha256` sidecar files, and the consolidated `SHA256SUMS` manifest:

| Asset | Platform | Size (bytes) | SHA-256 |
| --- | --- | ---: | --- |
| `hexu-installer-linux-x64` | Linux x64 (static musl GUI installer) | `<bytes>` | `<64-hex-digest>` |
| `hexu-installer-windows-x64.exe` | Windows x64 (GUI installer) | `<bytes>` | `<64-hex-digest>` |
| `hexu-ui-linux-x64.AppImage` | Linux x64 (AppImage) | `<bytes>` | `<64-hex-digest>` |
| `hexu-ui-linux-x64.flatpak` | Linux x64 (Flatpak bundle) | `<bytes>` | `<64-hex-digest>` |
| `hexu-ui-macos.dmg` | macOS 13+ (universal arm64 + x64) | `<bytes>` | `<64-hex-digest>` |

When an optional platform asset (such as `hexu-ui-macos.dmg`) attaches after initial publication, update the checksums table and `SHA256SUMS` together once the upload completes.

## Full changelog link

End every release note with a single compare link to the previous tag on the same track:

```markdown
**Full Changelog:** https://github.com/hexuai/<repo>/compare/<previous-tag>...<new-tag>
```

## Template

```markdown
Desktop installers and packages for `hexuai/hexu-ui@hexu-ui-vX.Y.Z`.

## New Features
- Add `<feature>` so users can `<outcome>` (#123).

## Improvements
- Reduce `<operation>` latency by `<measured amount>` (#124).

## Bug Fixes
- Fix `<symptom>` when `<condition>` (#125).

## Chores
- Pin `hexu-paseo` to `<commit>` and bundled plugins to `<commit>` (#126).

## Verification & Checksums

Verify downloads with `sha256sum --strict -c SHA256SUMS` (Linux/macOS) or `Get-FileHash` (Windows).

| Asset | Platform | Size (bytes) | SHA-256 |
| --- | --- | ---: | --- |
| `<asset-name>` | `<platform>` | `<bytes>` | `<sha256>` |

**Full Changelog:** https://github.com/hexuai/<repo>/compare/<previous-tag>...<new-tag>
```

## Pre-publish checklist

- Every bullet matches a merged commit between `<previous-tag>` and `<new-tag>`.
- Every listed asset exists on the GitHub release and its SHA-256 matches the API digest, `.sha256` sidecar, and `SHA256SUMS`.
- Breaking changes and upgrade steps include exact commands and rollback paths.
- Release notes contain zero em/en dashes, zero personal paths, and zero AI attribution.
