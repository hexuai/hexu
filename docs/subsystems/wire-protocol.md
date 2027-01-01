# Wire protocol (TP1 / TP3)

Version-negotiated binary WebSocket protocol (**TP3**, legacy **TP1**) between TPUI and compatible daemons, falling back to Standard Paseo JSON. Change steps: [updating-wire-protocol.md](../cookbook/updating-wire-protocol.md).

## Implementations

Changes MUST remain bit-exact across all three codecs:

| Implementation | Location | Role |
| --- | --- | --- |
| Rust client | [native/tpui/src/turbopaseo.rs](../../native/tpui/src/turbopaseo.rs), `native/tpui/src/turbopaseo/` | Encodes C2S requests; decodes S2C super-frames directly into protocol structs or slot-addressed deltas (no JSON DOM) |
| C N-API server | [native/tp3-napi/tp3_native.c](../../native/tp3-napi/tp3_native.c) | Native Zstd/LZ4 dictionary codec (`tp3_native.node`, built via `scripts/build-tp3-native.mjs`) |
| TypeScript server | `paseo/packages/protocol/src/turbopaseo.ts`, `turbopaseo-node.ts` | Server framing, outbound coalescing, static dictionary, Node deflate/Zstd |

`native/tpui/mobile/` compiles [turbopaseo.rs](../../native/tpui/src/turbopaseo.rs) via `#[path]`, so child modules MUST keep explicit `#[path = "..."]` attributes.

## Negotiation and compatibility

- **Feature gating:** negotiated during handshake and exposed via `state.features()`. Non-Paseo backends keep `ServerFeatures::turbopaseo = 0` ([backends.md](../reference/backends.md#leave-features-out)).
- **Compression:** shared 2 KB Zstd static dictionary (`native/tpui/src/tp3_zstd.dict`, `TP3_STATIC_DICT`) plus streaming LZ4/Zstd bounded by `TP_MAX_FRAME_BYTES` (32 MB).
- **Tolerance:** new reply fields MUST be optional/defaulted; new tagged enums MUST carry `#[serde(other)]`.

## Fixtures and benchmarks

[scripts/tp-wire-fixture.ts](../../scripts/tp-wire-fixture.ts) builds/checks bidirectional fixtures (`tp1.bin`, `tp3.bin`, `tp1-c2s.bin`, `tp3-c2s.bin`) against [native/tpui/testdata/](../../native/tpui/testdata/); `make tpui-wire-check` validates both directions against `paseo/`. Payloads and encode latencies: [performance-network.md](../performance/performance-network.md).
