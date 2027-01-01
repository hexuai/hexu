# Can Hexu cut build and release time by 99%?

Measure the interval from a release push to the moment all required files and checksums are public. For workflow dispatches, stop at verified artifacts. Report optional macOS delivery separately. An unchanged component can be over 99% faster while the release is still minutes away.

## Budget and critical path

A 99% cut gives a budget of 0.01 times the original seconds. Use the longest required path through the build graph, including runner waits, setup, cache transfer, validation, packaging and publication. Count parallel jobs once at their join.

| Baseline supplied for planning | Seconds | 99% budget | Proposed operational goal | Reduction at that goal |
| --- | ---: | ---: | ---: | ---: |
| Server, Windows x64 | 4,080-6,660 | 40.8-66.6s | 60s | 98.53-99.10% |
| Server, Linux x64 | 2,100-2,700 | 21-27s | 30s | 98.57-98.89% |
| UI, Linux x64 | 3,720 | 37.2s | 90s | 97.58% |
| UI, Windows or macOS | 900-1,200 | 9-12s | 90s | 90-92.50% |
| CLI | 360-540 | 3.6-5.4s | 20s | 94.44-96.30% |
| Installer | 480-600 | 4.8-6s | 20s | 95.83-96.67% |

For example, 110 minutes to 60 seconds saves 99.09%. The immediate UI milestone of 8-12 minutes saves 80.65-87.10% against 62 minutes. A 30-90 second published release is a separate intermediate goal. A constant 10 second publisher already exceeds the entire CLI and installer 99% budgets.

### Measured workflow paths

The following samples use Actions creation time as a proxy for push time. They do not capture any delay between a local commit and a pushed tag.

| Workflow sample | Required path in seconds | Total |
| --- | --- | ---: |
| [Server build-only trial](https://github.com/hexuai/hexu-server/actions/runs/53120370332) | Windows wait 922 + build 6,651 + join 2 + clean Windows startup 81 | 7,656s to verified inputs |
| [UI 1.1.14-2](https://github.com/hexuai/hexu-ui/actions/runs/53117721850) | Linux wait 193 + job 3,213 + Flatpak wait 9 + job 171 + publish wait 114 + job 25 | 3,725s |
| [CLI 1.1.8](https://github.com/hexuai/hexu-cli/actions/runs/53120302057) | Linux wait 33 + job 145 + publish wait 210 + job 15 | 403s |
| [Installer 1.0.1](https://github.com/hexuai/hexu/actions/runs/53120307604) | Windows wait 325 + job 66 + publish wait 56 + job 10 | 457s |

These runs predate the changes below. The server Linux job took 3,673s in this sample, above the planning range. Both Linux and Windows smoke tests waited for the slower required binary. The UI Windows job took 1,259s. Its two Linux-hosted Darwin slices took 1,014s and 1,074s, followed by a 41s DMG job. The optional DMG became available 221s after required publication. A faster Linux binary alone moves the bottleneck to Windows because Flatpak currently waits for both.

## Server

### Skip work by identity

Use the [plugin artifact cache](https://github.com/hexuai/hexu-server/pull/16) and [Darwin transport](https://github.com/hexuai/hexu-server/pull/20) for Linux x64, Windows x64, Darwin arm64 and Darwin x64. Prior Linux measurements for the full plugin stage were 1,553s cold and 0.84s unchanged, a 99.946% cut. Keep client and server keys independent. Cache each bundled plugin by its effective input, including code, runtime and native toolchain.

[Plugin sharding](https://github.com/hexuai/hexu-server/pull/23) plans misses before distributing them. In parallel, [the core matrix](https://github.com/hexuai/hexu-server/pull/26) and [content-addressed layers](https://github.com/hexuai/hexu-server/pull/28) separate CLI and web assets, daemon worker, sidecars and runtime on Linux and Windows. [Darwin core reuse](https://github.com/hexuai/hexu-server/pull/27) keeps those four targets together on each existing Mac runner. Cache the compiler's dependency sources as part of the runtime. Key by the checked-out backend SHA, OS, architecture, compiler and SDK versions, flags, speech pin, patches, dependency sources and build rules. Keep gateway Rust changes and plugin-only pin changes independent. Refresh native programs on a backend or toolchain change. Validate the digest and the complete set before use.

On a four-vCPU Linux VM with prebuilt backend npm output, static libraries and Rust gateway target, an earlier [seven-binary prototype](https://github.com/hexuai/hexu-server/commit/85225583a92ddf23de8b62244e7952d2298827ff) packaged the pinned Alias plugin and gateway in 1,295.62s with empty native object and artifact caches. With the previous artifact directory, fresh package outputs and no compiler dependency directory it took 139.60s. Restoring the 241 MiB backend record from disk took 0.904s. All seven hashes matched. The client and server plugin phase went from 206.48s to 0.11s. Both checksum files verified and both packages ran Alias with the compiler disabled. This sample excludes downloading the artifact and the rest of the plugin set. It predates the four-part format. It is evidence for avoiding recompilation, with no native macOS timing claim.

A 5s restore leaves 4.096s to transfer that record after local work. At 241 MiB uncompressed that needs at least 58.84 MiB/s before protocol overhead. Measure the compressed size and unpack time on the actual runner. The CLI part includes web assets, so keep their build inputs and license inventory in the invalidation tests. Continue building the current gateway, payload ID, launcher and release manifest. Check the complete packaged set on clean hosts.

### Cold path and Windows

The [Windows trial](https://github.com/hexuai/hexu-server/actions/runs/53120370332) spent 160.292s on client libraries and 3,324.877s on native server sidecars. C compilation accounted for 3,120.633s of the latter. The generated translation units already split the program, use size optimization for plugins and share headers. A header change can invalidate every object. The small per-unit compiler processes and shell launches are worth profiling on Windows. Link time alone cannot recover 52 minutes.

| Alias client target, Linux build host | Cold compiler | Local artifact hit |
| --- | ---: | ---: |
| Windows x64 via Zig | 59.42281s | 0.00860s |
| Darwin arm64 | 22.63118s | 0.00738s |
| Darwin x64 | 20.78069s | 0.00747s |
| Linux x64 | 15.53510s | 0.00773s |

Each pair used separate staging directories, a target-specific key and a byte comparison. Check platform format plus the plugin evaluation and free exports. The Linux library also ran 50 evaluation/free cycles. The Darwin experiment used a Zig driver adapter. The Windows client result does not prove that native Windows sidecars, terminal integration or speech libraries cross-link or run. Those require target-specific libraries, import checks, and execution on a clean Windows host.

A Linux Alias client flag sweep produced 1,228,160 bytes in 15.04s at `-Oz`, 1,829,648 in 24.82s at `-O1` and 3,756,584 in 8.25s at `-O0`. Rendered output agreed after excluding time-dependent subscription IDs. Keep the release flags. The fastest build more than tripled the library size and the test did not establish runtime parity.

A [two-sidecar Windows experiment](https://github.com/hexuai/hexu-server/actions/runs/53135040244) took 668.886s serial and 626.788s concurrent on the same runner. Its comparison step failed, so treat this only as scheduling evidence. Each sidecar generated about a thousand units. For a 180s cold target, 3,324.877s / 180s requires at least 19 perfectly balanced four-core equivalents. One 32-core host at equal per-core throughput bottoms out around 416s. Reserving 30s for fixed costs raises the ideal minimum to 23 four-core equivalents or three 32-core hosts. The slowest indivisible sidecar also has to fit the remaining 150s.

1. Generate one immutable target manifest. Distribute cache misses by historical duration across Linux builders. Isolate object directories, bound nested compiler jobs by allocated cores and record the maximum shard time.
2. Test a full Windows sidecar with the same target triple, CRT, data layout, native libraries and pinned compiler as the release. Include the shared headers, generated C, compiler, target and flags in any object cache. Compare cache lookup cost with per-unit compile cost.
3. Reassemble by digest. Reject a missing, duplicate or wrong-platform result. Verify PE imports, native plugin handshake and startup with compilation disabled before retiring native compilation. Retain a native fallback for unsupported inputs.

### Portable plugins

The [WASM v1 server examples](wasm-server-plugin-poc.md) each compile once for all targets. Fresh C and Rust builds on the disposable Linux VM took 0.16s and 0.24s. Repeats took 0.07s and 0.01s. The 1,997-byte and 3,207-byte modules were byte-identical across repeats and exposed the required v1 exports. [Server packaging](https://github.com/hexuai/hexu-server/pull/22) now stages declared modules without either plugin compiler and ships a shared Wasmi helper for import-free guests. Check that the target daemon actually includes the helper.

The [Alias migration](https://github.com/hexuai/paseo-alias/pull/3) reports 18.161s for the old Linux UI library plus 166.665s for the server. Its shared 40,115-byte guest built in a median 0.349s over 11 clean builds, a saving of 184.477s of serial work. The helper added 44.81s once on a cold build, shared across guests. The release can stage an already checked guest directly. This is the first real migration, with a bounded settings map and a separate runtime compatibility test.

If a complete replacement really cost the proposed 0.07-0.15s in total, the 3,300s Windows plugin budget would shrink by 3,299.85-3,299.93s and the 1,553s Linux budget by 1,552.85-1,552.93s. These are upper bounds. Port one real plugin at a time and measure total guest compilation, host startup, memory, tools, permissions, storage, IPC and UI behavior before removing its native fallback. An example counter cannot establish the cost of porting the full suite.

## UI

### Reuse training without losing startup locality

[Same-revision PGO reuse](https://github.com/hexuai/hexu-ui/pull/50) reduced a release retry from 46m49s to 17m51s. [Terminal library reuse](https://github.com/hexuai/hexu-ui/pull/52) reduced that build step from 199s to 1s. Keep those paths. [Limit the macOS GPU job](https://github.com/hexuai/hexu-ui/pull/53) to relevant PRs and leave cross-checks enabled. Replaying 30 merged PRs selected four for native GPU tests. Skipping the job on a workflow-only change saved 13m34s of runner occupancy in the reference case. That saving belongs to PR capacity.

[Warm targets and cross-release training](https://github.com/hexuai/hexu-ui/pull/63) address two independent misses.

1. Rust records the profile in target crate dep-info. Writing identical bytes with a new timestamp invalidated 416 crates. Keep the profile in place when contents and checksums agree. Keep packed crash symbols intact on a no-op rebuild. The repeated production binary and AppImage build took 8.13s including 0.34s in Cargo with zero crate compiles. The executable was byte-identical.
2. On a revision miss, look up the exact training artifact from a successful release tag or an explicit refresh on main. Keep tool versions, optimization mode, codegen units, build rules, training workload and locked dependencies in the key. Exclude the application version from the normalized manifests. The final binary still uses current source, revision and version.
3. Keep the root library and binary symbol identities recorded at training. A 1.1.14 to 1.1.15 manifest-only change altered the Rust library identifier and matched zero of the old 5,623 library references without this step. Check the profile and startup list, keep the existing linker requirement that at least 95% of matched startup code stays together, and compare the full startup section with the original verified size. Retrain on a failed restore, optimizer failure or loss of more than 1% of startup bytes. Use the manual `refresh_pgo` input on main when a workload changes significantly.

In the four-vCPU Linux experiment at revisions `33046af` and `d48e9f5`, the old Linux release used Fat LTO with four units because the Makefile sets the unit count from the runner. Only CI files differed. The training pass took 1,514.9s. The complete run including cold Ghostty took 2,904.77s and had an early VM interruption. The other VM restored the training files with Ghostty prepared and an empty Cargo target, then built the executable and AppImage in 974.76s. Use the timed training pass to isolate the saving. The end-to-end runs had different setup costs.

Independent fresh training matched 328,107 of 328,107 function names and hashes. LLVM measured 98.124% edge overlap. The lists shared 22,484 names out of 22,487 original and 22,526 fresh. Both 96,016,016-byte binaries grouped 9,206,029 bytes of functions in a 9,214,036-byte `.text.start`. Only eight bytes differed in that section, exactly the embedded revision suffix. Both AppImages and executables passed checksums, version and GLIBC 2.28 checks.

| Launch to first frame swap, milliseconds | Fresh training p50 / p95 | Restored p50 / p95 |
| --- | ---: | ---: |
| X11, new home | 200.297 / 231.135 | 200.173 / 225.776 |
| X11, second start | 110.548 / 123.219 | 110.539 / 119.871 |
| Wayland, new home | 182.717 / 223.985 | 182.702 / 211.181 |
| Wayland, second start | 103.411 / 108.276 | 102.969 / 122.432 |

These are 48 alternating launch pairs per display on one disposable VM, with software rendering, a warm filesystem and isolated home directories. Use `--bench-startup-json` with a monotonic launch timestamp, an unused loopback URL and the `first_frame_swapped_exit` event. The second Wayland p95 was higher. Retain tail-latency monitoring on actual hardware. In five headless `--bench` runs the median default, heavy and board frame costs went from 96.30, 125.14 and 118.14 microseconds to 95.19, 124.16 and 117.68 microseconds.

A separate point-release simulation changed 1.1.14 to 1.1.15 with the earlier Fat/4 profile and a warm Cargo target. Only the root crate compiled. Binary and AppImage took 895.58s, then 9.23s unchanged with 0.37s in Cargo. Both version checks, both checksums and the GLIBC 2.28 ceiling passed. The repeat binary was identical. The 96,029,088-byte executable grouped 9,213,680 bytes in a 9,221,700-byte startup section. Matching symbol identifiers cannot prevent all control flow changes. Watch the optimizer's hash mismatch diagnostics on source edits, even when the layout check passes.

### Compilation and distribution

| Linux-hosted operation | Elapsed | Output |
| --- | ---: | ---: |
| Windows x64, Fat LTO, 1 unit | 1,046.35s | 91,983,360 B |
| Windows x64, Thin LTO, 1 unit | 600.91s | 89,770,496 B |
| [Windows x64, Thin LTO, 16 units](https://github.com/hexuai/hexu-ui/pull/62) | 423.24s | 94,447,104 B |
| Windows x64, Thin LTO, 16 units, warm point release | 243.98s | 94,447,616 B |
| Darwin arm64, Thin LTO, 1 unit | 938.93s | 117,242,992 B |
| Darwin arm64, Thin LTO, 16 units | 857.10s | 131,167,264 B |

The Windows builds start after SDK setup. The Darwin jobs include terminal library setup. Both Darwin binaries passed signature checks with 551 imports from 20 libraries. At 16 units, size grew 2.68% on Windows against Fat/1 and 11.88% on Darwin against Thin/1. Windows resource and import checks passed. Native desktop latency still needs target hardware. The release workflow already builds Windows with xwin and both Darwin slices with Zig and Rust LLD, then packages the universal DMG on Linux.

[Seed empty targets](https://github.com/hexuai/hexu-ui/pull/64) from a trusted manual main build. Preserve runner-local directories on hits. The dependency snapshots exclude the UI crate and final outputs. Touching the checkout after restoring the dependencies rebuilt 17 crates on both targets. Windows took 262.11s plus 1.99s local extraction of 614,787,550 bytes. Darwin arm64 took 379.08s plus 2.04s extraction of 502,660,814 bytes. Ghostty was already available on the Darwin restore. Verify imports, resources, signatures and versions on every build. The Darwin binary hashes differed after rebuilding. Treat these as functional checks. Log network time separately and bypass restoration when it costs more than the work saved.

All 20 Gust workers connected in an isolated Linux trial with Gust 0.9.1 and 24 Cargo jobs. All 567 traced compiler calls stayed on the coordinator. Unsupported compiler options, code generation flags and the native linker prevented distribution. Keep the existing sccache fallback for eligible work. Supporting PGO would require transferring the profile once per worker, including its digest in action keys and proving compatible outputs. Raising job count alone cannot distribute a serial Fat LTO link. The production linker uses two LLD links for section discovery and placement. A different linker must implement both the map and linker script contracts.

### Optimizer decisions

- [Earlier mixed LTO trial](https://github.com/hexuai/hexu-ui/pull/47) reduced the grouped code from 8,994,455 to 12,135 bytes. In the reverse experiment, Thin LTO with 16 units using a Fat/4 profile took 649.70s including AppImage. It grouped 289,789 bytes, produced a 110,792,936-byte executable, and slowed the median default frame from 96.30 to 122.40 microseconds. Reject mixed profiles.
- Run training and profile use with the same LTO mode, unit count and toolchain. Matched Thin/16 took 725.10s for training plus 636.67s for profile use and packaging, 1,361.77s with Ghostty already present. The 112,913,072-byte binary grew 17.6% relative to the 1.1.14 Fat/4 reference and grouped 8,656,783 bytes in an 8,671,687-byte startup section. Checksums and GLIBC passed. The Linux Makefile's CPU-based unit count takes precedence over the Cargo manifest unless explicitly set.
- A linker order file can reuse stable symbol order but cannot recreate the branch, inlining and hotness data in the profile. Compare it against the current LLD script with the same inputs. A BOLT trial requires a relocation-preserving ELF, representative execution samples, rechecking symbols after rewriting, and portable startup validation. Neither alternative has a measured speedup here.

The short paired screen below uses 12 launches per display and three headless frame runs per build. The versions differ by the point-release simulation. These are software-rendered medians. The frame cost increase warrants a hardware check before forcing 16 units on Linux.

| Matched training and use | X11 new / repeat (ms) | Wayland new / repeat (ms) | Default / heavy / board (microseconds) |
| --- | ---: | ---: | ---: |
| Fat/4 point release | 203.088 / 109.780 | 181.553 / 104.116 | 94.00 / 126.97 / 117.98 |
| Thin/16 | 210.553 / 110.387 | 182.326 / 105.436 | 102.87 / 135.72 / 130.84 |

A proposed 12-minute budget is 30s of queue and setup, 420s for the slower of the Linux and Windows builds, 180s for Flatpak and 90s for final transfer and publication. Move Flatpak runtime preparation off the serial path and start packaging as soon as the verified Linux input arrives. Keep the Windows gate on publication. For 37.2s, all heavy builds and Flatpak preparation must already be complete before the release request. A changed application binary and a new version cannot be served from an unrelated tag.

## CLI and installer

The [CLI release workflow](https://github.com/hexuai/hexu-cli/blob/main/.github/workflows/release.yml) already runs the four targets on Linux. Use the existing pinned SDK setup and persistent, target-specific Cargo directories. The [Windows SDK cache](https://github.com/hexuai/hexu-cli/pull/12) previously cut setup from 99s to 18s. Cross-compilation avoids a Windows or Mac build queue. For Windows MSVC, use the pinned xwin SDK and LLVM tools. For Darwin, keep both architecture jobs, SDK and deployment target checks. Run native tests separately where required for portability.

| CLI target, four-vCPU Linux host | Empty Cargo target | Immediate no-op |
| --- | ---: | ---: |
| Linux x64 musl | 44.92s | 0.07s |
| Windows x64 MSVC | 38.38s | 0.08s |
| Darwin x64 | 43.05s | 1.57s |
| Darwin arm64 | 47.08s | 1.71s |

These are build-only samples with tools and downloads ready. Repeats produced the same hashes. No-op timings exclude test execution, a version bump, cross-platform runtime checks and publishing.

[Parallel CLI verification](https://github.com/hexuai/hexu-cli/pull/24) overlaps five test executables, the release build, portable checks and installer tests subject to their dependencies. The Linux build and verification stage took 103.69s before and 70.81s after with separate empty targets. Repeats took 53.55s and 22.21s. All four musl binaries had SHA-256 `1fae2dc77596dd57929a847a3d29e11e81b2537988fd2d2ff22f6e3799896f11`. The same 159 Rust tests ran. The installer suite passed 25 with one opt-in skip. [All four build jobs](https://github.com/hexuai/hexu-cli/actions/runs/53141006723) finished in 123s including setup and upload.

The [standalone installer](../../.github/workflows/installer-release.yml) ships a Windows x64 GUI. Linux and Darwin users install through the CLI distribution. Keep that product boundary. [Reuse the CLI cross-build action](https://github.com/hexuai/hexu/pull/452) with a pinned revision, sparse checkout, locked MSVC build, tag validation, PE architecture, GUI subsystem, import and checksum checks. Keep Windows CI for native execution.

- The old workflow waited 325s for Windows and took 66s to build. The Linux-hosted trials reached verified uploads in [130s with cold tools](https://github.com/hexuai/hexu/actions/runs/53140760409) and [41s on a repeat](https://github.com/hexuai/hexu/actions/runs/53141021232). SDK setup dropped from 100s to 14s. The build and check step took 19s and 18s. These dispatches omit publication.
- With tools ready on a disposable VM, the installer build and PE checks took 19.73s fresh, 11.42s after touching the checkout and 0.14s unchanged. The 27 host tests and positive and negative version checks passed.

## What remains on the critical path

These are allocation limits for a warm release, in seconds. Parallelize the work inside each column. Measure the cost of transferring a cache and rebuilding any edited source within the build column. Include inter-job queues wherever they occur.

| Target | Queue and setup | Longest build path | Package and verify | Publish | Total |
| --- | ---: | ---: | ---: | ---: | ---: |
| Server Windows | 5 | 15 | 30 | 10 | 60 |
| Server Linux | 3 | 9 | 13 | 5 | 30 |
| UI | 5 | 40 | 35 | 10 | 90 |
| CLI | 2 | 6 | 8 | 4 | 20 |
| Installer | 2 | 9 | 5 | 4 | 20 |

The two server rows share one publication gate. Even the old 81s Windows startup check exceeds the entire proposed 60s path. The 22.21s CLI test path and 41s installer workflow also exceed their 20s targets before publishing. Prioritize runner availability, preinstalled checked tools, and early testing of immutable inputs. A release can promote a previously verified output only when the source, embedded version, target, build configuration, dependencies and final bytes match. Keep write access isolated to the publisher. Never take executable release inputs from untrusted PR runs.

### How to verify progress

1. For each run record the revision, release identifier, runner architecture, effective CPU count, memory, compiler and SDK versions, optimization flags, artifact sizes, cache identity, hit or miss and transfer duration. Track empty targets, changed-source builds, version bumps and exact repeats separately.
2. On an isolated Linux release runner use the pinned tool setup from the corresponding workflow. For UI, run `make -j2 dist appimage HEXU_UI_PGO=1`. Compare `objdump -h builds/hexu-ui/hexu-ui`, the linker's grouped byte count, profile overlap, frame costs, first swaps and dynamic symbol versions. Check the binary, AppImage, Flatpak and any crash symbols before publication.
3. For server, rerun the release with a known successful cache run. Change a plugin, a backend pin and a gateway source independently. Check which shards miss. Run `HEXU_RELEASE_BINARY=dist/hexu-server-linux-x64 node --test scripts/prebuilt-release.test.ts` on the isolated runner. Check the release install and every plugin on clean Linux and Windows machines.
4. For each repository inspect the job timestamps and dependencies with `gh run view RUN_ID --json createdAt,updatedAt,jobs`. Use the actual asset availability time for published tags. Report median and p95 over comparable runs, including failed restores and compulsory retraining. Verify startup and installation independently of the elapsed time.

No full release in these measurements reached a 99% reduction. The nearest repeatable gains are skipping unchanged components and avoiding a second training build. The remaining time belongs to real source changes, serial linking, packaging, runtime checks, queues and transfer.
