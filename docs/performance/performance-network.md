# Network and wire protocol performance

In the full-session benchmark, Turbopaseo Binary Wire v3 (TP3) used 48.1× less payload (-97.9%) and 25.6× fewer packets than Standard Paseo JSON over WebSocket.

[Performance log](performance.md#turbopaseo-binary-wire-v3-tp3--2-stage-pgo-tpui--tp3_nativenode) · [Documentation index](../README.md#performance-and-benchmarks)

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/charts/perf-wire-tp3-dark.svg"><img src="../images/charts/perf-wire-tp3-light.svg" alt="Bar charts comparing Standard Paseo JSON and TP3 wire benchmarks and Dict-Zstd encode latency. Exact values are in the tables below." width="640"></picture><br><sub>Lower is better</sub></p>

## Session traffic

The benchmark recorded both the full session and its live packet count on December 29, 2026.

| Metric | Standard Paseo JSON over WebSocket | TP3 |
| --- | ---: | ---: |
| Full session payload | 377,452 B | 7,842 B |
| Full session packets | 769 | 30 |
| Live packets | 764 | 29 |

## Compressed payloads

The WAN frame and cold timeline had different smallest measured encodings. Dict-Zstd reduced the WAN frame to 230 B. Zstd reduced the timeline to 2,228 B.

| Payload | Standard Paseo JSON | TP3 Dict-Zstd | TP3 Zstd | TP3 DictDeflate | TP3 LZ4 |
| --- | ---: | ---: | ---: | ---: | ---: |
| WAN frame | 3,638 B | 230 B | 311 B | | 391 B |
| Cold 180-entry timeline | 57,676 B | | 2,228 B | 2,519 B | 4,593 B |

Blank cells indicate that the benchmark results give no value for that combination.

## Dict-Zstd encode latency

The encode benchmark ran 1,000 encodes of a 4,125 B input. The native addon reuses a persistent `ZSTD_CCtx` and `ZSTD_CDict`.

| Encoder | Latency per encode |
| --- | ---: |
| `node:zlib` | 42.97 µs |
| `tp3_native.node` | 1.12 µs |

The native encoder was 38.4× faster in this benchmark.

## Local TP3 transport

The [live cross-process test](../../native/tpui/src/daemon_socket.rs) completed in 0.01 s. Its name is `daemon_socket::tests::live_cross_process_memfd_shm_io_uring_and_zstd_e2e`.

The test connects over `tp3.sock` and receives `server_info` before `flushThenSendFds` passes the shared-memory file descriptor with `SCM_RIGHTS`. It exercises `memfd`, Tokio `AsyncFd` and multishot `io_uring` (`IORING_POLL_ADD_MULTI`), and reads with zero-allocation `next_into()`. It verifies Dict-Zstd frames encoded by `libzstd` and decoded by `ruzstd::FrameDecoder`, plus `DIFF_CHUNK` (`0x27`), `QUEUE_UPDATE` (`0x28`), `FS_FILE_UPDATE` (`0x29`), and `PING`/`PONG`.
