# Upstream candidates

Fixes found in external projects during this work, with verification status.

[All documentation](../README.md) · [Paseo findings](#findings-in-paseo) · [Verification](#verification-pass-of-2026-11-10) · [Sandboxed agents](#agents-in-a-sandbox-2026-12-29)

## Sent and checked (2026-11-10)

- **ws 8.20.0 (`emitErrorAndClose`, `lib/websocket.js`):** JSDoc `@param {Error} The error to emit` omits param name (`err` untyped in TS/scriptc; also `senderOnError` on `master` 8.22.2). Fix: `@param {Error} err The error to emit`. Sent: https://github.com/websockets/ws/pull/2356.
- **ws 8.20.0 (`createError`, `lib/receiver.js`):** redundant `Error|RangeError` union (`@return {Error}` suffices); `master` not checked; cosmetic, not sent.
- **undici-types 6.21.0 (`fetch.d.ts`):** `BodyMixin` lacked `bytes()` (fixed in 8.12.4; `@types/node` 20 pins `~6.21.0`); nothing to send.
- **@modelcontextprotocol/sdk 1.29.0:** `.js` subpaths matched `"./*"` → nonexistent `dist/esm/types.js.d.ts` (still in 1.32.2 `v1.x`; reported as #2701: Deno fails with TS2307, stricter resolvers/scriptc report "no declarations", confirmed via `tsc --traceResolution`). Fix: `"./*.js": { "types": "./dist/esm/*.d.ts", "import": "./dist/esm/*.js", "require": "./dist/cjs/*.js" }`. Duplicates open https://github.com/modelcontextprotocol/typescript-sdk/pull/2702 (#2740 closed); drop local patch once released in a 1.x release.
- **qrcode 1.5.4 (`lib/core/segments.js`):** deprecated Annex B `unescape(encodeURIComponent(s)).length` (`Buffer.byteLength` works); cosmetic, last push 2024-08-23 (128 issues), not sent.
- **Paseo (`fetch` ignores `HTTP_PROXY`/`HTTPS_PROXY` on Node 26):** 12/22 `network.test.ts` fail on `main` (`4c9c59e`, 0.15.4, Node 26.13.0): Node 26's bundled undici 8 reads `Symbol.for("undici.globalDispatcher.2")`, while locked undici 7.24.8 sets only `.1` (undici 7.27.0 sets both, nodejs/undici#5319; affected: checkouts or installs with undici 7.24.8-7.26.x on Node 26; unaffected: fresh npm 7.30.2, CI/Docker/Nix Node 22, Electron Node 24; repro in `.scratch/proxy-node26/`). Sent 2026-11-10: https://github.com/getpaseo/paseo/issues/9282, https://github.com/getpaseo/paseo/pull/9283 (`undici: ^7.27.0`, 22/22 on `63ea3e5`, Linux Node 26.13.0 only).
- **zod 4.4.3:** eager per-instance closures in `ZodType`/`ZodString` moved to prototypes in 4.5.0 (2026-08-28; verified in 4.5.0/4.6.0/4.6.7 `v4/classic/schemas.js`). Paseo `main` (`525ee7f`) locks 4.4.3; unsent because `zod-aot` patches zod internals ([docs/protocol-validation.md](https://github.com/getpaseo/paseo/blob/main/docs/protocol-validation.md)).
- **Paseo CLI eager schema load:** static imports in `packages/cli/src/cli.ts` pull `@getpaseo/client` (`messages.js`) in 5 modules and `HubHttpClient` in `createHubCommand`. `paseo --version` (`525ee7f`, zod 4.4.3, Node 26.13.1): `3.54G → 1.36G` ins, `199 → 89 MB`; identical output on 44/44 offline & 16/17 online commands (`provider ls` races detection). Added `cli-startup.test.ts`; `stop.test.ts` preloads client in `beforeAll` (5 s timeout). Sent 2026-11-13: https://github.com/getpaseo/paseo/pull/9500 (`perf/cli-lazy-daemon-client`).
- **Paseo `resources.snapshot` RPC:** on-demand Linux/macOS/Windows host, GPU, and per-process net I/O gated on `daemon.read` with optional fields. Sent: https://github.com/getpaseo/paseo/pull/15475.

## Findings in Paseo

- **Speech native memory:** `speech/providers/local/` calls `free?.()` on `sherpa-onnx-node` 1.12.28 objects that lack `free` (GC finalizers release them; see [Not sent](#not-sent)); drop calls.
- **MCP SDK dep:** `@hono/node-server` resolves to 1.19.14 via `@modelcontextprotocol/sdk` 1.29.0 (`^1.19.9`); newer SDKs reportedly accept `^1.19.9 || ^2.0.5` (unchecked; informational).

## Verification pass of 2026-11-10

Checked 14 findings on Paseo `main` (`63ea3e5`) + upstream default branches, Linux, Node 26.13.0, npm 12.2.2 (`.scratch/upstream-fixes/`). Paseo closes PRs by default and may reopen accepted ones (closed != rejected); QA sections quote commands/output and untested scope.

### Sent

- **Paseo `CLAUDECODE`/`CLAUDE_CODE_ENTRYPOINT` leak:** `buildSelfNodeCommand` (`packages/server/src/server/paseo-env.ts`) overlaid provider env on `process.env`, restoring stripped vars for `node`/`bun` Claude launches (6/11 `agent.env.test.ts` failed on `main`; fixed: `paseo-env` 8/8, `spawn` 9/9, `agent.env` 11/11; real Claude CLI and macOS/Windows untested; related #3618, PR #8577). Sent: https://github.com/getpaseo/paseo/issues/9286, https://github.com/getpaseo/paseo/pull/9287.
- **Paseo Linux `fs.watch` deleted-dir ghost child:** deleting a watched dir reported `dir/dir` / `dir/nested/nested` (Linux backend resolved self-delete name against dir; new test failed 3/3 on `main`, passed 5/5 with `same/same` file test + all 5 file-observer files; macOS/Windows untested). Sent: https://github.com/getpaseo/paseo/issues/9288, https://github.com/getpaseo/paseo/pull/9289.
- **Paseo flaky `worker-terminal-manager.test.ts`:** test checked PID immediately after socket refused connections before exit (failed 3/4 twice on `main`; waiting for PID passed 6/6 alone, 2/2 file; closes #8581). Sent: https://github.com/getpaseo/paseo/pull/9290.
- **pino-pretty 13.1.3 (`BuildStreamOpts` JSDoc):** TS ignores `@property` on alias `@typedef {PinoPrettyOptions}` (missing `destination`, `append`, `mkdir`, `sync`; 7/20 `tsc --checkJs` errors on `10aba39` → 0/14; `npm run lint` + 351/351 tests passed; `npm run test:types` not run; `index.d.ts` unaffected). This repository's owner opened https://github.com/pinojs/pino-pretty/pull/697; maintainer opened https://github.com/pinojs/pino-pretty/pull/698 adding `jsdoc -r index.js lib/` (jsdoc 4.x rejects `&` in #697 at `index.js:171`, passes #698; no syntax satisfies both; recommend closing #697 for #698).
- **Paseo `packages/cli/src/commands/plugin/scaffold.test.ts`:** destructured `npm pack --dry-run --json` as array; npm 12 returns keyed object (1/6 failed on `525ee7f` → 6/6 on npm 12.2.2; also accepts npm 11.21.2's array; server tests: open PRs #8534/#8551). Sent 2026-11-13: https://github.com/getpaseo/paseo/pull/9495.

### Reported without a fix

Reproduced on unmodified `main` (`63ea3e5`):
- **Cycle schema `{"$ref": "#"}`:** ajv throws `RangeError: Maximum call stack size exceeded` at validation (`json-schema-validator.test.ts`), escaping `getStructuredAgentResponse` (CLI rethrows, OpenCode fails turn, no crash). https://github.com/getpaseo/paseo/issues/9292.
- **`headless-terminal.test.ts` "buffer pool offset" (Node 26):** assumes pooled Buffer offset 0 (`poolSize`), Node 26 starts at 48 (width check passes; test-only). https://github.com/getpaseo/paseo/issues/9293.
- **`github-service.test.ts:941` slow poll cadence (Node 26):** second poll lands at 125000 vs 120000 (+5 s slot) regardless of system date; CI passes on Node 22; cause unknown, only Node 26 could be tested. https://github.com/getpaseo/paseo/issues/9294.

### Not sent

- `controller.test.ts:585` `livePaths.map(lstat)` (Node 26 rejects array index as options; already #8572, closed unmerged PR #8580).
- `index.posix.test.ts` npm 12 `npm pack --json` (tracked in #7794, PRs #8534/#8551).
- `acp-startup-exit.test.ts` `DEP0205` (caused by `tsx` 4.21.0 `module.register()`, not Paseo).
- `ParsedDiffFile` missing `oldPath` (all `checkout-git.ts` producers set it; drifted dup type) & `toCodexMcpConfig` `{ type: never }` (valid exhaustiveness check).
- `quick-format-unescaped` skipping `args[0]` after object format (asserted by own tests).
- `sherpa-onnx-node` 1.12.28 missing `free()` / ignored Kokoro `dictDir` (`.scratch/sherpa/upstream/`: GC finalizers release objects; C API marks `dict_dir` unused).

## Agents in a sandbox (2026-12-29)

Checked on Paseo `main` (`68de943`) while adding Claude Code sandboxing to `tpui` bug reports:
- **Claude `SandboxNetworkAccess` title:** Claude Code 2.1.358 showed raw tool name + `{"host":"example.com"}`; fix shows "Allow network access to example.com" (verified Linux with real agent, new test fails on `main`, `agent.test.ts` 158/158; `tpui` formats locally too). Sent: https://github.com/getpaseo/paseo/issues/15487, https://github.com/getpaseo/paseo/pull/15488.
- **Codex `apps`/`plugins`/`shell_tool` switches:** `providerOptions.features` rejects them, leaving user apps/MCP reachable. Not sent: open https://github.com/getpaseo/paseo/pull/10625 adds all three; user Codex MCP servers stay reachable unless overridden by name, so `tpui` still treats Codex as unsandboxed.
