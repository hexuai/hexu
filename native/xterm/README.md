# xterm for the native daemon

The native terminal worker and daemon use xterm.js built from its TypeScript sources, because the
minified npm bundles fail under Porffor: `@xterm/headless` takes it for a browser and stops at
startup, and with that fixed they later throw "Cannot access 'e' before initialization".
`make porffor-xterm` compiles these files to JavaScript, and the Makefile aliases `@xterm/headless`, `@xterm/addon-serialize` and
`@xterm/addon-unicode-graphemes` to the result.

## Layout

- `upstream/`: generated vendor tree. Make edits through `local.patch`.
- `scripts/vendor.ts`: rebuilds `upstream/` from an xterm.js clone, or checks it with
  `--check`. It copies the listed files at the pinned commits, rewrites imports to
  relative paths, then applies `local.patch`.
- `headless.ts`, `addon-serialize.ts`, `addon-unicode-graphemes.ts`: the entries.

`local.patch` makes three changes:

- `Platform.ts`: `isNode` is `true`, since Porffor's `navigator.userAgent` is not Node's.
- `SerializeAddon.ts` and `utf32ToString`: strings are joined from arrays, because `+=` is slow in
  Porffor. Serializing takes 64 % fewer instructions with this.
- `SerializeAddon.ts`: one type is imported from where the headless commit has it.

After a change of the patch, the pins or the Porffor revision, run `make porffor-xterm-check`. It
compares what the native build prints for `native/porffor/xterm-smoke.mjs` with the npm packages
under Node, and needs `make porffor-deps` first.

## Upstream

| Package | Version | xterm.js commit |
| --- | --- | --- |
| `@xterm/headless` | 6.1.0-beta.334 | `08829c7eb6279dda2a9e86df901353a1a89858ca` |
| `@xterm/addon-unicode-graphemes` | 0.5.0-beta.330 | `08829c7eb6279dda2a9e86df901353a1a89858ca` |
| `@xterm/addon-serialize` | 0.14.0 | `f447274f430fd22513f6adbf9862d19524471c04` |

Pins come from the installed packages' `package.json` `commit` fields. Every headless bundle source map entry (`sourcesContent`) and the serialize addon's shipped `src/SerializeAddon.ts` match their commits byte for byte. Type-only modules
(`*/Types.ts`, `data/EscapeSequences.ts`, the typings) are not in the source maps and come from
the same commits. The serialize addon uses `src/browser/Types.ts` and `src/common/Color.ts` from
the headless commit: between the two commits they differ only in imports, types, a `parseInt`
radix and a `transparent` keyword, none on the path the addon takes.

## Limits

- `SerializeAddon.serializeAsHTML({ onlySelection: true })` throws a `TypeError`, as it does
  under Node for a headless terminal.
- Not tested natively: OSC 52 and the kitty keyboard and image protocols.
