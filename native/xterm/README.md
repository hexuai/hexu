# xterm for the native daemon

Compiled from xterm.js TypeScript sources (minified npm bundles fail under Porffor: `@xterm/headless` misdetects a browser, then throws `"Cannot access 'e' before initialization"`). `make porffor-xterm` builds JS; Makefile aliases `@xterm/headless`, `@xterm/addon-serialize`, and `@xterm/addon-unicode-graphemes` to the output.

## Layout

- `upstream/`: generated tree (edit `local.patch`, not these files).
- `scripts/vendor.ts`: rebuilds `upstream/` from an xterm.js clone (copies pinned files, rewrites imports to relative paths, applies `local.patch`; `--check` verifies).
- `headless.ts`, `addon-serialize.ts`, `addon-unicode-graphemes.ts`: entrypoints.

`local.patch`: sets `isNode = true` in `Platform.ts` (Porffor's `navigator.userAgent` differs from Node's); joins arrays instead of `+=` in `SerializeAddon.ts` and `utf32ToString` (-64% ins); fixes one `SerializeAddon.ts` type import to match headless. Run `make porffor-xterm-check` (needs `make porffor-deps`; compares `native/porffor/xterm-smoke.mjs` vs npm on Node) after changing the patch, pins, or Porffor revision.

## Upstream

| Package | Version | xterm.js commit |
| --- | --- | --- |
| `@xterm/headless` | 6.1.0-beta.334 | `08829c7eb6279dda2a9e86df901353a1a89858ca` |
| `@xterm/addon-unicode-graphemes` | 0.5.0-beta.330 | `08829c7eb6279dda2a9e86df901353a1a89858ca` |
| `@xterm/addon-serialize` | 0.14.0 | `f447274f430fd22513f6adbf9862d19524471c04` |

Pins match `package.json` `commit`. Headless `sourcesContent` and `SerializeAddon.ts` match byte-for-byte; type modules (`*/Types.ts`, `data/EscapeSequences.ts`, typings) come from the same commits. `SerializeAddon` uses headless's `src/browser/Types.ts` and `src/common/Color.ts` (diffs: imports, types, `parseInt` radix, `transparent`; none on addon path).

## Limits

- `SerializeAddon.serializeAsHTML({ onlySelection: true })` throws `TypeError`, matching Node headless.
- Untested natively: OSC 52, kitty keyboard/image protocols.
