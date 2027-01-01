# Updating the TP wire protocol

Update TP1/TP3 across Rust, C N-API, and `paseo/`, regenerate fixtures, and verify desktop, mobile, and Node parity. Protocol details: [wire-protocol.md](../subsystems/wire-protocol.md).

## Prerequisites

- Initialized `paseo/` (`git submodule update --init paseo`) + `make porffor-deps`.
- Rust 1.98+, Zig 0.17+, Bun (use a `sortie` VM for heavy compiles: [development.md](../development.md#heavy-builds-on-sortie-vms)).

## Steps

1. **Preserve compatibility:** gate incompatible wire changes via version negotiation (`state.features()`); make new reply fields optional/defaulted and add `#[serde(other)]` on new tagged enums.
2. **Update all three codecs together:**
   - Rust: [native/tpui/src/turbopaseo.rs](../../native/tpui/src/turbopaseo.rs) and `native/tpui/src/turbopaseo/` (keep explicit `#[path = "..."]` for mobile).
   - C N-API: [native/tp3-napi/tp3_native.c](../../native/tp3-napi/tp3_native.c) (pass `--portable` to `scripts/build-tp3-native.mjs` for distributed builds).
   - TypeScript: `paseo/packages/protocol/src/turbopaseo.ts` and `turbopaseo-node.ts`.
3. **Regenerate S2C fixtures:**

   ```sh
   bun scripts/tp-wire-fixture.ts write native/tpui/testdata
   ```

4. **Push `paseo/` to `maci0/paseo` first** before committing the submodule pointer here.

## Verify

1. Bidirectional Rust/TS wire check: `make tpui-wire-check`
2. Mobile crate tests: `cargo test --manifest-path native/tpui/mobile/Cargo.toml --locked`
3. Node baseline check: `make paseo-check`
4. Record material payload or encode-latency shifts in [performance-network.md](../performance/performance-network.md).
