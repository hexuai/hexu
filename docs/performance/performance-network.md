# Network and wire protocol performance

2026-12-29 benchmark: hexu Binary Wire v3 (TP3) cut session payload 97.9% vs Standard Paseo JSON over WebSocket (labeled **Legacy JSON** in charts).

[Performance log](performance.md#hexu-binary-wire-v3-tp3--2-stage-pgo-hexu-ui--tp3_nativenode) · [Documentation index](../README.md#performance-and-benchmarks)

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/charts/perf-wire-tp3-dark.svg"><img src="../images/charts/perf-wire-tp3-light.svg" alt="Bar charts comparing Standard Paseo JSON and TP3 wire benchmarks and Dict-Zstd encode latency. Exact values are in the tables below." width="640"></picture><br><sub>Lower is better</sub></p>

## Session traffic

| Metric | Standard Paseo JSON | TP3 | Reduction |
| --- | ---: | ---: | ---: |
| Full session payload | 377,452 B | 7,842 B | 48.1× smaller |
| Full session packets | 769 | 30 | 25.6× fewer |
| Live packets | 764 | 29 | |

## Timeline and WAN compression

Cold timeline: 180 uncached entries. WAN frame: single 3,638 B update. Blank cells = unreported. Zstd led timeline (**25.9×** smaller vs JSON); Dict-Zstd led WAN (**15.8×** smaller).

| Encoding | Cold timeline | WAN frame |
| --- | ---: | ---: |
| Standard Paseo JSON | 57,676 B | 3,638 B |
| TP3 LZ4 | 4,593 B | 391 B |
| TP3 DictDeflate | 2,519 B | |
| TP3 Zstd | **2,228 B** | 311 B |
| TP3 Dict-Zstd | | **230 B** |

## Encode latency

1,000 Dict-Zstd encodes of 4,125 B (compression only). Native addon reuses `ZSTD_CCtx` + `ZSTD_CDict` (**38.4×** faster).

| Encoder | Latency per encode |
| --- | ---: |
| `node:zlib` | 42.97 µs |
| `tp3_native.node` | **1.12 µs** |

## Local transport

Same-host TP3 uses shared memory; [cross-process test](https://github.com/hexuai/hexu-ui/blob/main/src/daemon_socket.rs) (`daemon_socket::tests::live_cross_process_memfd_shm_io_uring_and_zstd_e2e`, 0.01 s) verifies:

- **Connect:** `tp3.sock` → `server_info`.
- **Share memory:** daemon sends `memfd` FD via `flushThenSendFds` + `SCM_RIGHTS`.
- **Receive:** Tokio `AsyncFd` + multishot `io_uring` (`IORING_POLL_ADD_MULTI`); zero-alloc `next_into()`.
- **Decode/respond:** `libzstd` Dict-Zstd → `ruzstd::FrameDecoder`; checks `DIFF_CHUNK` (0x27), `QUEUE_UPDATE` (0x28), `FS_FILE_UPDATE` (0x29), `PING`/`PONG`.
