# xterm for the native daemon

Built from xterm.js TypeScript sources because minified npm bundles fail under Porffor (`@xterm/headless` misdetects a browser and stops; past that, throws `"Cannot access 'e' before initialization"`). `make porffor-xterm` compiles to JS; Makefile aliases `@xterm/headless`, `@xterm/addon-serialize`, and `@xterm/addon-unicode-graphemes` to the output.

## Layout

- `upstream/`: generated vendor tree (edit via `local.patch`).
- `scripts/vendor.ts`: rebuilds `upstream/` from an xterm.js clone (copies pinned files, rewrites imports to relative paths, applies `local.patch`; `--check` verifies).
- `headless.ts`, `addon-serialize.ts`, `addon-unicode-graphemes.ts`: entrypoints.

`local.patch` makes three changes: sets `isNode = true` in `Platform.ts` (Porffor's `navigator.userAgent` differs from Node's); joins arrays instead of `+=` in `SerializeAddon.ts` and `utf32ToString` (-64% instructions); fixes one type import in `SerializeAddon.ts` to match the headless commit. After changing the patch, pins, or Porffor revision, run `make porffor-xterm-check` (requires `make porffor-deps`; compares native `native/porffor/xterm-smoke.mjs` output against npm under Node).

## Upstream

| Package | Version | xterm.js commit |
| --- | --- | --- |
| `@xterm/headless` | 6.1.0-beta.334 | `08829c7eb6279dda2a9e86df901353a1a89858ca` |
| `@xterm/addon-unicode-graphemes` | 0.5.0-beta.330 | `08829c7eb6279dda2a9e86df901353a1a89858ca` |
| `@xterm/addon-serialize` | 0.14.0 | `f447274f430fd22513f6adbf9862d19524471c04` |

Pins match `package.json` `commit` fields. Headless `sourcesContent` and `SerializeAddon.ts` match byte-for-byte; type-only modules (`*/Types.ts`, `data/EscapeSequences.ts`, typings) come from the same commits. `SerializeAddon` uses `src/browser/Types.ts` and `src/common/Color.ts` from the headless commit (diffs: imports, types, `parseInt` radix, `transparent` keyword; none on addon path).

## Limits

- `SerializeAddon.serializeAsHTML({ onlySelection: true })` throws `TypeError`, matching Node headless.
- Untested natively: OSC 52, kitty keyboard/image protocols.
