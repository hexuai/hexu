# Network and wire protocol performance

In the December 29, 2026 benchmark, Turbopaseo Binary Wire v3 (TP3) moved the same session data with 97.9% fewer payload bytes than Standard Paseo JSON over WebSocket. The charts label that baseline **Legacy JSON**.

[Performance log](performance.md#turbopaseo-binary-wire-v3-tp3--2-stage-pgo-tpui--tp3_nativenode) · [Documentation index](../README.md#performance-and-benchmarks)

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/charts/perf-wire-tp3-dark.svg"><img src="../images/charts/perf-wire-tp3-light.svg" alt="Bar charts comparing Standard Paseo JSON and TP3 wire benchmarks and Dict-Zstd encode latency. Exact values are in the tables below." width="640"></picture><br><sub>Lower is better</sub></p>

## Session traffic

Payload bytes show how much session data the connection has to carry. Smaller payloads take less bandwidth, which matters most on slow or metered connections. Packet counts show how many packets the benchmark recorded for the full session and its live portion.

| Metric | Standard Paseo JSON | TP3 | Reduction |
| --- | ---: | ---: | ---: |
| Full session payload | 377,452 B | 7,842 B | 48.1× smaller |
| Full session packets | 769 | 30 | 25.6× fewer |
| Live packets | 764 | 29 | |

## Timeline and WAN compression

The cold timeline measures the bytes needed to load 180 conversation entries before they are cached. The WAN frame measures the bytes needed for a single 3,638 B update over a wide-area connection. Smaller transfers can help a cold timeline load or a remote update arrive sooner on a bandwidth-limited connection.

| Encoding | Cold timeline | WAN frame |
| --- | ---: | ---: |
| Standard Paseo JSON | 57,676 B | 3,638 B |
| TP3 LZ4 | 4,593 B | 391 B |
| TP3 DictDeflate | 2,519 B | |
| TP3 Zstd | **2,228 B** | 311 B |
| TP3 Dict-Zstd | | **230 B** |

Blank cells indicate unreported measurements. Among the measured codecs, Zstd produced the smallest timeline at **25.9× smaller** than JSON, and Dict-Zstd produced the smallest WAN frame at **15.8× smaller**.

## Encode latency

Encode latency is how long the sender spends compressing an update before it can transmit it. This benchmark ran 1,000 Dict-Zstd encodes of a 4,125 B input. The native addon reuses its compression context (`ZSTD_CCtx`) and prepared dictionary (`ZSTD_CDict`).

| Encoder | Latency per encode |
| --- | ---: |
| `node:zlib` | 42.97 µs |
| `tp3_native.node` | **1.12 µs** |

The native encoder ran **38.4× faster** in this benchmark. These timings measure compression alone.

## Local transport

When the desktop app and daemon run on the same machine, TP3 can pass updates through shared memory. The [cross-process test](../../native/tpui/src/daemon_socket.rs) verifies that the two processes can connect, exchange compressed updates, and respond to a ping. The full test completed in 0.01 s.

| Step | What the test verifies |
| --- | --- |
| Connect | The app connects over `tp3.sock` and receives `server_info`. |
| Share memory | The daemon passes the `memfd` file descriptor using `flushThenSendFds` and `SCM_RIGHTS`. |
| Receive an update | The app uses Tokio `AsyncFd` and multishot `io_uring` (`IORING_POLL_ADD_MULTI`) for notifications and reads frames with zero-allocation `next_into()`. |
| Decode and respond | The app decodes Dict-Zstd frames from `libzstd` with `ruzstd::FrameDecoder`. The test also checks `DIFF_CHUNK` (0x27), `QUEUE_UPDATE` (0x28), `FS_FILE_UPDATE` (0x29), and the `PING`/`PONG` round trip. |

Test name: `daemon_socket::tests::live_cross_process_memfd_shm_io_uring_and_zstd_e2e`.
