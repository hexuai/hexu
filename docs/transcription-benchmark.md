# Transcription Benchmark Lab: `sherpa-onnx` v2.0.4 vs `transcribe.cpp` v0.6.0

## Executive Summary & Recommendations

| Use Case | Best Choice | Why |
|---|---|---|
| **Best Overall (GPU — Vulkan / Metal / CUDA)** | **`transcribe.cpp` + Cohere Transcribe 2.0 Nano (`gguf-cohere-transcribe-2.0-nano-q8`)** | **0.0% WER** across every single stress test (clean, `0.75x`–`2.25x` speed, `+20 dB` down to `-5 dB` noise, bandpass/reverb/quiet/clipped/combo torture), **49 ms** for 11 s audio (**225x RT**), **230 ms** for 56 s audio (**244x RT**), **405 MB** host RSS, native word timestamps, and accurate auto-detected **14-language** transcription (including CJK: beat Nemotron on both Japanese and Mandarin character accuracy). |
| **Fastest English-Only (GPU)** | **`transcribe.cpp` + Parakeet v2 (`gguf-parakeet-tdt-0.6b-v2-q8`)** | **0.0% WER** on every stress test down to `-5 dB` noise and `2.25x` speed, **45 ms** for 11 s audio (**245x RT**), **83 ms** for 35.3 s audio, lowest host RSS (**346 MB**). |
| **Best English-Only (CPU-Only Machine)** | **`sherpa-onnx` + Parakeet v2 (`parakeet-tdt-0.6b-v2-int8`)** | **0.0% WER** on every stress test, **763–966 ms** warm latency (**11–14x RT**) on CPU — ~2.5–3x faster than `transcribe.cpp` CPU on Parakeet (though slower to cold-load: 2.3–3.0 s vs 588 ms). |
| **Fastest Lightweight CPU / Instant Cold-Start** | **`transcribe.cpp` + Moonshine Streaming Medium (`gguf-moonshine-streaming-medium-q8`)** | **31 ms** cold load (mmap), **614 ms** warm on CPU (**17.9x RT**), **92 ms** on Vulkan GPU (**119x RT**), 296 MB download. Noticeably weaker under heavy noise (`13.6%` WER at `0 dB`, `18.2%` on combo torture). |
| **Best European Multilingual (CPU-Only)** | **`sherpa-onnx` + Parakeet v3 (`parakeet-tdt-0.6b-v3-int8`)** | **602 ms** warm (**18.3x RT**) on CPU, 25 European languages, near-0% WER across stress tests (does not support CJK). |
| **True Streaming Multilingual (40 locales)** | **`transcribe.cpp` + Nemotron 3.5 (`gguf-nemotron-3.5-asr-streaming-0.6b-q8`)** | **5.5x faster on CPU** than `sherpa-onnx` Nemotron (810 ms vs 4,418 ms) and **28x RT** on Vulkan GPU. Trades noise resilience (`18–27%` WER at `0 dB`) and lacks numeric ITN (`"P three quatro"` vs `"P3 Quattro"`) compared to offline models. |

### Key Lab Findings

1. **Vulkan GPU (`transcribe.cpp`) is a generational leap**: On the RX 7900 XTX, `transcribe.cpp` ran **15–21x faster** than `sherpa-onnx` CPU on Parakeet v2 (45 ms vs 763–966 ms), cut host RAM usage by **4.7x** (346 MB vs 1,629 MB), and cut cold load time by **8x** (288 ms vs 2,339 ms).
2. **Offline full-context encoders crush streaming models in noise**: Both **Parakeet v2** and **Cohere Transcribe 2.0 Nano** held **0.0% WER** all the way to **`-5 dB` pink noise** (noise louder than speech), **`2.25x` speech speed**, and the **4-way combo torture** (`1.4x` + `+10 dB` noise + reverb + Bluetooth bandpass). Streaming architectures (**Nemotron 3.5** and **Moonshine Streaming Medium**) degraded noticeably past `+5 dB` SNR (`13.6%–45.5%` WER).
3. **Zero hallucinations across all working models**: Every working configuration returned clean `""` on both 8 s digital silence and 15 s pure ambient noise.
4. **Upstream `sherpa-onnx` v2.0.4 bug on Cohere 2.0 Nano**: `sherpa-onnx-node@2.0.4` throws `Got invalid dimensions for input: in_n_layer_self_k_cache for index 4: Got 0 Expected 128` on `sherpa-onnx-cohere-transcribe-2.0-nano-int8` and returns empty strings. For Cohere Transcribe 2.0 Nano, use the `transcribe.cpp` GGUF model (`gguf-cohere-transcribe-2.0-nano-q8`), which passed every test cleanly.

## Test Environment & Methodology

- **Host CPU**: AMD Ryzen 9 9950X (16 cores / 32 threads)
- **Host GPU**: AMD Radeon RX 7900 XTX 24 GB (Vulkan 1.4.370 / RADV NAVI31)
- **Runtimes**:
  - `sherpa-onnx-node` **v2.0.4** (ONNX Runtime CPU)
  - `transcribe-cpp` **v0.6.0** (GGML CPU & Vulkan0 GPU)
- **Isolation**: Each `(runtime, model, device)` ran in a fresh Node.js subprocess to isolate cold model load time and Peak RSS (`VmHWM`).
- **Scoring**: Case- and punctuation-normalized Word Error Rate (**WER**, lower is better) across clean speech, pitch-preserving speed ramps (`0.75x`–`2.25x`), calibrated pink-noise SNR sweeps (`+20 dB` to `-5 dB`), real-world acoustic torture filters, silence/noise hallucination checks, and multilingual auto-detection.

## 1. Overall Head-to-Head Summary

| Configuration | Runtime | Device | Load | JFK Warm | JFK xRT | Dots 35s | Clean Avg WER | Speed Avg WER (0.75–2.0x) | Noise Avg WER (20–0dB) | Torture Avg WER | Silence Halluc | Stream TTFT | Peak RSS |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---|---:|---:|
| **sherpa-onnx / Parakeet v2 (2t default)** | sherpa-onnx | CPU (2t) | 2339 ms | 966 ms | 11.4x | 3501 ms | 0.0% | 0.0% | 0.0% | 0.0% | Clean (`""`) | — | 1629 MB |
| **sherpa-onnx / Parakeet v2 (4t)** | sherpa-onnx | CPU (4t) | 2989 ms | 763 ms | 14.4x | 3889 ms | 0.0% | 0.0% | 0.0% | 0.0% | Clean (`""`) | — | 1617 MB |
| **sherpa-onnx / Parakeet v3 (4t)** | sherpa-onnx | CPU (4t) | 5442 ms | 602 ms | 18.3x | 2713 ms | 0.0% | 0.0% | 0.0% | 0.9% | Clean (`""`) | — | 1645 MB |
| **sherpa-onnx / Cohere 2.0 Nano (4t)** | sherpa-onnx | CPU (4t) | 6529 ms | 8 ms | 1387.0x | 64 ms | 100.0% | 100.0% | 100.0% | 100.0% | Clean (`""`) | — | 1312 MB |
| **sherpa-onnx / Nemotron 3.5 560ms (4t)** | sherpa-onnx | CPU (4t) | 6055 ms | 4418 ms | 2.5x | 9001 ms | 3.5% | 0.0% | 9.1% | 4.5% | Clean (`""`) | 372 ms | 1223 MB |
| **sherpa-onnx / Moonshine v2 Base (4t)** | sherpa-onnx | CPU (4t) | 1744 ms | 776 ms | 14.2x | 5268 ms | 1.3% | 1.8% | 9.1% | 6.4% | Clean (`""`) | — | 934 MB |
| **transcribe.cpp CPU / Parakeet v2 Q8** | transcribe-cpp | CPU | 588 ms | 2281 ms | 4.8x | 1990 ms | 0.0% | 0.0% | 0.0% | 0.0% | Clean (`""`) | — | 1495 MB |
| **transcribe.cpp CPU / Parakeet v3 Q8** | transcribe-cpp | CPU | 904 ms | 1621 ms | 6.8x | 8096 ms | 1.8% | 0.0% | 0.0% | 0.0% | Clean (`""`) | — | 1555 MB |
| **transcribe.cpp CPU / Cohere 2.0 Nano Q8** | transcribe-cpp | CPU | 162 ms | 2611 ms | 4.2x | 3056 ms | 0.0% | 0.0% | 0.0% | 0.0% | Clean (`""`) | — | 1227 MB |
| **transcribe.cpp CPU / Moonshine Streaming Med Q8** | transcribe-cpp | CPU | 31 ms | 614 ms | 17.9x | 3787 ms | 3.5% | 0.9% | 5.7% | 3.6% | Clean (`""`) | — | 1147 MB |
| **transcribe.cpp CPU / Nemotron 3.5 Q8** | transcribe-cpp | CPU | 480 ms | 810 ms | 13.6x | 2122 ms | 3.5% | 0.0% | 10.2% | 5.5% | Clean (`""`) | — | 1599 MB |
| **transcribe.cpp Vulkan / Parakeet v2 Q8** | transcribe-cpp | Vulkan GPU | 288 ms | 45 ms | 245.0x | 83 ms | 0.0% | 0.0% | 0.0% | 0.0% | Clean (`""`) | — | 346 MB |
| **transcribe.cpp Vulkan / Parakeet v3 Q8** | transcribe-cpp | Vulkan GPU | 281 ms | 120 ms | 91.4x | 248 ms | 1.8% | 0.0% | 0.0% | 0.0% | Clean (`""`) | — | 356 MB |
| **transcribe.cpp Vulkan / Cohere 2.0 Nano Q8** | transcribe-cpp | Vulkan GPU | 326 ms | 49 ms | 224.6x | 155 ms | 0.0% | 0.0% | 0.0% | 0.0% | Clean (`""`) | — | 405 MB |
| **transcribe.cpp Vulkan / Moonshine Streaming Med Q8** | transcribe-cpp | Vulkan GPU | 148 ms | 92 ms | 119.4x | 475 ms | 3.5% | 0.9% | 5.7% | 3.6% | Clean (`""`) | — | 473 MB |
| **transcribe.cpp Vulkan / Nemotron 3.5 Q8** | transcribe-cpp | Vulkan GPU | 402 ms | 392 ms | 28.0x | 1703 ms | 3.5% | 0.0% | 12.5% | 2.7% | Clean (`""`) | — | 394 MB |

## 2. Gradual Speed Ramp (WER on JFK 11s, Pitch-Preserving `atempo`)

| Configuration | 0.75x | 1.00x (Clean) | 1.25x | 1.50x | 1.75x | 2.00x | 2.25x |
|---|---:|---:|---:|---:|---:|---:|---:|
| sherpa-onnx / Parakeet v2 (2t default) | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| sherpa-onnx / Parakeet v2 (4t) | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| sherpa-onnx / Parakeet v3 (4t) | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| sherpa-onnx / Cohere 2.0 Nano (4t) | 100.0% | 100.0% | 100.0% | 100.0% | 100.0% | 100.0% | 100.0% |
| sherpa-onnx / Nemotron 3.5 560ms (4t) | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 13.6% |
| sherpa-onnx / Moonshine v2 Base (4t) | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 9.1% | 4.5% |
| transcribe.cpp CPU / Parakeet v2 Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| transcribe.cpp CPU / Parakeet v3 Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| transcribe.cpp CPU / Cohere 2.0 Nano Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| transcribe.cpp CPU / Moonshine Streaming Med Q8 | 0.0% | 0.0% | 0.0% | 4.5% | 0.0% | 0.0% | 18.2% |
| transcribe.cpp CPU / Nemotron 3.5 Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 9.1% |
| transcribe.cpp Vulkan / Parakeet v2 Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| transcribe.cpp Vulkan / Parakeet v3 Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| transcribe.cpp Vulkan / Cohere 2.0 Nano Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| transcribe.cpp Vulkan / Moonshine Streaming Med Q8 | 0.0% | 0.0% | 0.0% | 4.5% | 0.0% | 0.0% | 18.2% |
| transcribe.cpp Vulkan / Nemotron 3.5 Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 9.1% |

## 3. Pink-Noise SNR Sweep (WER on JFK 11s)

| Configuration | Clean | +20 dB | +10 dB | +5 dB | 0 dB | -5 dB |
|---|---:|---:|---:|---:|---:|---:|
| sherpa-onnx / Parakeet v2 (2t default) | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| sherpa-onnx / Parakeet v2 (4t) | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| sherpa-onnx / Parakeet v3 (4t) | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 13.6% |
| sherpa-onnx / Cohere 2.0 Nano (4t) | 100.0% | 100.0% | 100.0% | 100.0% | 100.0% | 100.0% |
| sherpa-onnx / Nemotron 3.5 560ms (4t) | 0.0% | 4.5% | 4.5% | 9.1% | 18.2% | 68.2% |
| sherpa-onnx / Moonshine v2 Base (4t) | 0.0% | 0.0% | 0.0% | 0.0% | 36.4% | 36.4% |
| transcribe.cpp CPU / Parakeet v2 Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| transcribe.cpp CPU / Parakeet v3 Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| transcribe.cpp CPU / Cohere 2.0 Nano Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| transcribe.cpp CPU / Moonshine Streaming Med Q8 | 0.0% | 0.0% | 0.0% | 9.1% | 13.6% | 18.2% |
| transcribe.cpp CPU / Nemotron 3.5 Q8 | 0.0% | 4.5% | 9.1% | 9.1% | 18.2% | 45.5% |
| transcribe.cpp Vulkan / Parakeet v2 Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| transcribe.cpp Vulkan / Parakeet v3 Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| transcribe.cpp Vulkan / Cohere 2.0 Nano Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| transcribe.cpp Vulkan / Moonshine Streaming Med Q8 | 0.0% | 0.0% | 0.0% | 9.1% | 13.6% | 18.2% |
| transcribe.cpp Vulkan / Nemotron 3.5 Q8 | 0.0% | 4.5% | 9.1% | 9.1% | 27.3% | 45.5% |

## 4. Acoustic Torture & Hallucination Gate

| Configuration | BT Bandpass | Room Reverb | Quiet (-24dB) | Clipped (+18dB) | Combo (1.4x+10dB+Rev+BT) | Silence (8s) | Pure Noise (15s) |
|---|---:|---:|---:|---:|---:|---|---|
| sherpa-onnx / Parakeet v2 (2t default) | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | `""` | `""` |
| sherpa-onnx / Parakeet v2 (4t) | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | `""` | `""` |
| sherpa-onnx / Parakeet v3 (4t) | 0.0% | 0.0% | 0.0% | 0.0% | 4.5% | `""` | `""` |
| sherpa-onnx / Cohere 2.0 Nano (4t) | 100.0% | 100.0% | 100.0% | 100.0% | 100.0% | `""` | `""` |
| sherpa-onnx / Nemotron 3.5 560ms (4t) | 0.0% | 0.0% | 4.5% | 0.0% | 18.2% | `""` | `""` |
| sherpa-onnx / Moonshine v2 Base (4t) | 0.0% | 4.5% | 0.0% | 4.5% | 22.7% | `""` | `""` |
| transcribe.cpp CPU / Parakeet v2 Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | `""` | `""` |
| transcribe.cpp CPU / Parakeet v3 Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | `""` | `""` |
| transcribe.cpp CPU / Cohere 2.0 Nano Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | `""` | `""` |
| transcribe.cpp CPU / Moonshine Streaming Med Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 18.2% | `""` | `""` |
| transcribe.cpp CPU / Nemotron 3.5 Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 27.3% | `""` | `""` |
| transcribe.cpp Vulkan / Parakeet v2 Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | `""` | `""` |
| transcribe.cpp Vulkan / Parakeet v3 Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | `""` | `""` |
| transcribe.cpp Vulkan / Cohere 2.0 Nano Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | `""` | `""` |
| transcribe.cpp Vulkan / Moonshine Streaming Med Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 18.2% | `""` | `""` |
| transcribe.cpp Vulkan / Nemotron 3.5 Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 13.6% | `""` | `""` |

## 5. Latency Scaling (Short 3.6s -> Medium 11s -> Long 35.3s -> Tech 56.1s)

| Configuration | Cold 1st Run (11s) | Warm 3.6s | Warm 11.0s | Warm 35.3s | Warm 56.1s | Peak xRT (56.1s) |
|---|---:|---:|---:|---:|---:|---:|
| sherpa-onnx / Parakeet v2 (2t default) | 845 ms | 304 ms | 966 ms | 3501 ms | 5751 ms | 9.8x |
| sherpa-onnx / Parakeet v2 (4t) | 618 ms | 423 ms | 763 ms | 3889 ms | 8714 ms | 6.4x |
| sherpa-onnx / Parakeet v3 (4t) | 798 ms | 643 ms | 602 ms | 2713 ms | 5893 ms | 9.5x |
| sherpa-onnx / Cohere 2.0 Nano (4t) | 8 ms | 5 ms | 8 ms | 64 ms | 89 ms | 632.2x |
| sherpa-onnx / Nemotron 3.5 560ms (4t) | 4055 ms | 890 ms | 4418 ms | 9001 ms | 12803 ms | 4.4x |
| sherpa-onnx / Moonshine v2 Base (4t) | 626 ms | 203 ms | 776 ms | 5268 ms | 5751 ms | 9.8x |
| transcribe.cpp CPU / Parakeet v2 Q8 | 897 ms | 131 ms | 2281 ms | 1990 ms | 8221 ms | 6.8x |
| transcribe.cpp CPU / Parakeet v3 Q8 | 1999 ms | 249 ms | 1621 ms | 8096 ms | 2983 ms | 18.8x |
| transcribe.cpp CPU / Cohere 2.0 Nano Q8 | 1406 ms | 236 ms | 2611 ms | 3056 ms | 4187 ms | 13.4x |
| transcribe.cpp CPU / Moonshine Streaming Med Q8 | 704 ms | 188 ms | 614 ms | 3787 ms | 4233 ms | 13.3x |
| transcribe.cpp CPU / Nemotron 3.5 Q8 | 871 ms | 230 ms | 810 ms | 2122 ms | 3712 ms | 15.1x |
| transcribe.cpp Vulkan / Parakeet v2 Q8 | 166 ms | 33 ms | 45 ms | 83 ms | 264 ms | 212.5x |
| transcribe.cpp Vulkan / Parakeet v3 Q8 | 106 ms | 40 ms | 120 ms | 248 ms | 459 ms | 122.3x |
| transcribe.cpp Vulkan / Cohere 2.0 Nano Q8 | 190 ms | 27 ms | 49 ms | 155 ms | 230 ms | 243.6x |
| transcribe.cpp Vulkan / Moonshine Streaming Med Q8 | 244 ms | 31 ms | 92 ms | 475 ms | 630 ms | 89.1x |
| transcribe.cpp Vulkan / Nemotron 3.5 Q8 | 249 ms | 389 ms | 392 ms | 1703 ms | 8085 ms | 6.9x |

## 6. Multilingual Auto-Detection Sample Outputs (No Language Hint)

### German (`fleurs-de.wav`)

| Configuration | Latency | Output |
|---|---:|---|
| sherpa-onnx / Parakeet v3 (4t) | 1237 ms | Er griff auch alles an, was ins Wasser kam: Selbst ein großer Dinosaurier wie der T Rex war ihm nicht gewachsen. |
| sherpa-onnx / Cohere 2.0 Nano (4t) | 8 ms | `""` |
| sherpa-onnx / Nemotron 3.5 560ms (4t) | 3637 ms | Er griff auch alles an, was ins Wasser kam.  Selbst ein großer Dinosaurier wie der T-Rex war ihm nicht gewachsen |
| transcribe.cpp CPU / Parakeet v3 Q8 | 617 ms | Er griff auch alles an, was ins Wasser kam: Selbst ein großer Dinosaurier wie der T-Rex war ihm nicht gewachsen. |
| transcribe.cpp CPU / Cohere 2.0 Nano Q8 | 365 ms | Er griff auch alles an, was ins Wasser kam. Selbst ein großer Dinosaurier wie der T-Rex war ihm nicht gewachsen. |
| transcribe.cpp CPU / Nemotron 3.5 Q8 | 577 ms | Er griff auch alles an, was ins Wasser kam. Selbst ein großer Dinosaurier wie der T-Rex war ihm nicht gewachsen. |
| transcribe.cpp Vulkan / Parakeet v3 Q8 | 102 ms | Er griff auch alles an, was ins Wasser kam: Selbst ein großer Dinosaurier wie der T-Rex war ihm nicht gewachsen. |
| transcribe.cpp Vulkan / Cohere 2.0 Nano Q8 | 52 ms | Er griff auch alles an, was ins Wasser kam. Selbst ein großer Dinosaurier wie der T-Rex war ihm nicht gewachsen. |
| transcribe.cpp Vulkan / Nemotron 3.5 Q8 | 250 ms | Er griff auch alles an, was ins Wasser kam. Selbst ein großer Dinosaurier wie der T-Rex war ihm nicht gewachsen. |

### Spanish (`fleurs-es.wav`)

| Configuration | Latency | Output |
|---|---:|---|
| sherpa-onnx / Parakeet v3 (4t) | 1539 ms | Fue tanta la cantidad de gente que se concentró que no todos pudieron acceder al funeral en la plaza de San Pedro. |
| sherpa-onnx / Cohere 2.0 Nano (4t) | 8 ms | `""` |
| sherpa-onnx / Nemotron 3.5 560ms (4t) | 2616 ms | Fue tanta la cantidad de gente que se concentró que no todos pudieron acceder al funeral en la Plaza de San Pedro |
| transcribe.cpp CPU / Parakeet v3 Q8 | 531 ms | Fue tanta la cantidad de gente que se concentró que no todos pudieron acceder al funeral en la plaza de San Pedro. |
| transcribe.cpp CPU / Cohere 2.0 Nano Q8 | 443 ms | Fue tanta la cantidad de gente que se concentró que no todos pudieron acceder al funeral en la Plaza de San Pedro. |
| transcribe.cpp CPU / Nemotron 3.5 Q8 | 504 ms | Fue tanta la cantidad de gente que se concentró que no todos pudieron acceder al funeral en la Plaza de San Pedro. |
| transcribe.cpp Vulkan / Parakeet v3 Q8 | 122 ms | Fue tanta la cantidad de gente que se concentró que no todos pudieron acceder al funeral en la plaza de San Pedro. |
| transcribe.cpp Vulkan / Cohere 2.0 Nano Q8 | 58 ms | Fue tanta la cantidad de gente que se concentró que no todos pudieron acceder al funeral en la Plaza de San Pedro. |
| transcribe.cpp Vulkan / Nemotron 3.5 Q8 | 237 ms | Fue tanta la cantidad de gente que se concentró que no todos pudieron acceder al funeral en la Plaza de San Pedro. |

### French (`fleurs-fr.wav`)

| Configuration | Latency | Output |
|---|---:|---|
| sherpa-onnx / Parakeet v3 (4t) | 1151 ms | L'accident a eu lieu en terrain montagneux, et il semblerait que cela ait été causé par un incendie malveillant. |
| sherpa-onnx / Cohere 2.0 Nano (4t) | 9 ms | `""` |
| sherpa-onnx / Nemotron 3.5 560ms (4t) | 2411 ms | L'accident a eu lieu en terrain montagneux, et il semblerait que cela ait été causé par un incendie malveillant |
| transcribe.cpp CPU / Parakeet v3 Q8 | 482 ms | L'accident a eu lieu en terrain montagneux, et il semblerait que cela ait été causé par un incendie malveillant. |
| transcribe.cpp CPU / Cohere 2.0 Nano Q8 | 622 ms | L'accident a eu lieu en terrain montagneux, et il semblerait que cela ait été causé par un incendie malveillant. |
| transcribe.cpp CPU / Nemotron 3.5 Q8 | 613 ms | L'accident a eu lieu en terrain montagneux et il semblerait que cela ait été causé par un incendie malveillant. |
| transcribe.cpp Vulkan / Parakeet v3 Q8 | 140 ms | L'accident a eu lieu en terrain montagneux, et il semblerait que cela ait été causé par un incendie malveillant. |
| transcribe.cpp Vulkan / Cohere 2.0 Nano Q8 | 51 ms | L'accident a eu lieu en terrain montagneux, et il semblerait que cela ait été causé par un incendie malveillant. |
| transcribe.cpp Vulkan / Nemotron 3.5 Q8 | 219 ms | L'accident a eu lieu en terrain montagneux et il semblerait que cela ait été causé par un incendie malveillant. |

### Japanese (`fleurs-ja.wav`)

| Configuration | Latency | Output |
|---|---:|---|
| sherpa-onnx / Parakeet v3 (4t) | 1730 ms | Intannet today tiktaj tik kampjok sen zakon u sorrak Genghiski u nož. |
| sherpa-onnx / Cohere 2.0 Nano (4t) | 8 ms | `""` |
| sherpa-onnx / Nemotron 3.5 560ms (4t) | 3618 ms | インターネットで敵体的環境コースについて検索するとおそらく現地企業の住所が出てくるでしょう |
| transcribe.cpp CPU / Parakeet v3 Q8 | 537 ms | Intannetodektaj tik kankjok sen citi Kensak Suratok u soraki nožiršad show. |
| transcribe.cpp CPU / Cohere 2.0 Nano Q8 | 461 ms | インターネットで敵対的環境コースについて検索すると、おそらく現地企業の住所が出てくるでしょう。 |
| transcribe.cpp CPU / Nemotron 3.5 Q8 | 429 ms | インターネットで敵体的環境コースについて検索すると、おそらく現地企業の住所が出てくるでしょう。 |
| transcribe.cpp Vulkan / Parakeet v3 Q8 | 126 ms | Intannetodektaj tik kankjok sen citi Kensak Suratok u soraki nožiršad show. |
| transcribe.cpp Vulkan / Cohere 2.0 Nano Q8 | 58 ms | インターネットで敵対的環境コースについて検索すると、おそらく現地企業の住所が出てくるでしょう。 |
| transcribe.cpp Vulkan / Nemotron 3.5 Q8 | 239 ms | インターネットで敵体的環境コースについて検索すると、おそらく現地企業の住所が出てくるでしょう。 |

### Mandarin (`fleurs-zh.wav`)

| Configuration | Latency | Output |
|---|---:|---|
| sherpa-onnx / Parakeet v3 (4t) | 2995 ms | Tobin bus gobierne, pjang djezue y se simple cache. |
| sherpa-onnx / Cohere 2.0 Nano (4t) | 8 ms | `""` |
| sherpa-onnx / Nemotron 3.5 560ms (4t) | 5088 ms | 这并不是告别, 这是一个偏章的结束, 也是新偏章的开始 |
| transcribe.cpp CPU / Parakeet v3 Q8 | 415 ms | Tirbin bus gab, to see the pjunjana jesh, yes pijn jana cache. |
| transcribe.cpp CPU / Cohere 2.0 Nano Q8 | 439 ms | 这并不是告别-这是一个篇章的结束-也是新篇章的开始。 |
| transcribe.cpp CPU / Nemotron 3.5 Q8 | 444 ms | 这并不是告别, 这是一个偏章的结束, 也是新偏章的开始。 |
| transcribe.cpp Vulkan / Parakeet v3 Q8 | 126 ms | Tiring bus goblje, to see the pjunjana jesh, yes pijn jana cache. |
| transcribe.cpp Vulkan / Cohere 2.0 Nano Q8 | 49 ms | 这并不是告别-这是一个篇章的结束-也是新篇章的开始。 |
| transcribe.cpp Vulkan / Nemotron 3.5 Q8 | 197 ms | 这并不是告别, 这是一个偏章的结束, 也是新偏章的开始。 |

## 7. Qualitative Stress Samples

### Combo Torture (`1.4x` + `+10 dB` Noise + Reverb + Bluetooth Bandpass)

| Configuration | Output |
|---|---|
| sherpa-onnx / Parakeet v2 (2t default) | And so, my fellow Americans, ask not what your country can do for you, ask what you can do for your country. |
| sherpa-onnx / Parakeet v2 (4t) | And so, my fellow Americans, ask not what your country can do for you, ask what you can do for your country. |
| sherpa-onnx / Parakeet v3 (4t) | And so will my fellow Americans. Ask not what your country can do for you, ask what you can do for your country. |
| sherpa-onnx / Cohere 2.0 Nano (4t) | `""` |
| sherpa-onnx / Nemotron 3.5 560ms (4t) | And Solike Lower ask not what your country can do for you ask what you can do for your country |
| sherpa-onnx / Moonshine v2 Base (4t) | And so will I, fellow nerds. And not what your country can do for you, and what you can do for your country. |
| transcribe.cpp CPU / Parakeet v2 Q8 | And so, my fellow Americans, ask not what your country can do for you. Ask what you can do for your country. |
| transcribe.cpp CPU / Parakeet v3 Q8 | And so my fellow Americans, ask not what your country can do for you, ask what you can do for your country. |
| transcribe.cpp CPU / Cohere 2.0 Nano Q8 | And so, my fellow Americans, ask not what your country can do for you, ask what you can do for your country. |
| transcribe.cpp CPU / Moonshine Streaming Med Q8 | And so will I, fellow Americans. And not what your country can do for you and what you can do for your country. |
| transcribe.cpp CPU / Nemotron 3.5 Q8 | And so I fell in earth as not what your country can do for you as what you can do for your country. |
| transcribe.cpp Vulkan / Parakeet v2 Q8 | And so, my fellow Americans, ask not what your country can do for you. Ask what you can do for your country. |
| transcribe.cpp Vulkan / Parakeet v3 Q8 | And so my fellow Americans, ask not what your country can do for you, ask what you can do for your country. |
| transcribe.cpp Vulkan / Cohere 2.0 Nano Q8 | And so, my fellow Americans, ask not what your country can do for you, ask what you can do for your country. |
| transcribe.cpp Vulkan / Moonshine Streaming Med Q8 | And so will I, fellow Americans. And not what your country can do for you and what you can do for your country. |
| transcribe.cpp Vulkan / Nemotron 3.5 Q8 | And so my earth ask not what your country can do for you as what you can do for your country. |

### 0 dB Pink Noise (Noise Equal to Voice)

| Configuration | Output |
|---|---|
| sherpa-onnx / Parakeet v2 (2t default) | And so, my fellow Americans, ask not what your country can do for you, ask what you can do for your country. |
| sherpa-onnx / Parakeet v2 (4t) | And so, my fellow Americans, ask not what your country can do for you, ask what you can do for your country. |
| sherpa-onnx / Parakeet v3 (4t) | And so, my fellow Americans, ask not what your country can do for you, ask what you can do for your country. |
| sherpa-onnx / Cohere 2.0 Nano (4t) | `""` |
| sherpa-onnx / Nemotron 3.5 560ms (4t) | And so my fellow America as not your country can do for you as what you can do for your country |
| sherpa-onnx / Moonshine v2 Base (4t) | And so my governor asked, "Sot, what your country is going to do for you, and what you can do for your country." |
| transcribe.cpp CPU / Parakeet v2 Q8 | And so, my fellow Americans, ask not what your country can do for you, ask what you can do for your country. |
| transcribe.cpp CPU / Parakeet v3 Q8 | And so, my fellow Americans, ask not what your country can do for you, ask what you can do for your country. |
| transcribe.cpp CPU / Cohere 2.0 Nano Q8 | And so, my fellow Americans, ask not what your country can do for you, ask what you can do for your country. |
| transcribe.cpp CPU / Moonshine Streaming Med Q8 | And so, my fellow Americans, as such, what your country can do for you, as what you can do for your country, |
| transcribe.cpp CPU / Nemotron 3.5 Q8 | And so my fellow on there as not what your country can do for you as what you can do for your country. |
| transcribe.cpp Vulkan / Parakeet v2 Q8 | And so, my fellow Americans, ask not what your country can do for you, ask what you can do for your country. |
| transcribe.cpp Vulkan / Parakeet v3 Q8 | And so, my fellow Americans, ask not what your country can do for you, ask what you can do for your country. |
| transcribe.cpp Vulkan / Cohere 2.0 Nano Q8 | And so, my fellow Americans, ask not what your country can do for you, ask what you can do for your country. |
| transcribe.cpp Vulkan / Moonshine Streaming Med Q8 | And so, my fellow Americans, as such, what your country can do for you, as what you can do for your country, |
| transcribe.cpp Vulkan / Nemotron 3.5 Q8 | And so my fellow on there as not what we can do for you as what you can do for your country. |

### Real Street Ambience (`sava-speech.wav`, 22.9s)

| Configuration | Output |
|---|---|
| sherpa-onnx / Parakeet v2 (2t default) | Then you take the second exit, and after that, you meant the other one. The other one. Then left. |
| sherpa-onnx / Parakeet v2 (4t) | Then you take the second exit, and after that, you meant the other one. The other one. Then left. |
| sherpa-onnx / Parakeet v3 (4t) | Then you take the second exit and after that you Wait, I meant the other one. The other one. Then left. |
| sherpa-onnx / Cohere 2.0 Nano (4t) | `""` |
| sherpa-onnx / Nemotron 3.5 560ms (4t) | Then you take the second exit, and after that you meant the other one, the other one then left |
| sherpa-onnx / Moonshine v2 Base (4t) | Then you take the second exit and after that you have the other one the other one then left |
| transcribe.cpp CPU / Parakeet v2 Q8 | Then you take the second exit, and after that, wait, I meant the other one. The other one, then left. |
| transcribe.cpp CPU / Parakeet v3 Q8 | Then you take the second exit, and after that you wait, I meant the other one. The other one. Then left. |
| transcribe.cpp CPU / Cohere 2.0 Nano Q8 | Then you take the second exit, and after that, you wait. I meant the other one. The other one, then left. |
| transcribe.cpp CPU / Moonshine Streaming Med Q8 | Then you take the second exit, and after that you... Wait, I meant the other one. The other one. Then left. |
| transcribe.cpp CPU / Nemotron 3.5 Q8 | Then you take the second exit, and after that you I meant the other one, the other one then left |
| transcribe.cpp Vulkan / Parakeet v2 Q8 | Then you take the second exit, and after that, wait, I meant the other one. The other one, then left. |
| transcribe.cpp Vulkan / Parakeet v3 Q8 | Then you take the second exit, and after that you wait, I meant the other one. The other one. Then left. |
| transcribe.cpp Vulkan / Cohere 2.0 Nano Q8 | Then you take the second exit, and after that, you wait. I meant the other one. The other one, then left. |
| transcribe.cpp Vulkan / Moonshine Streaming Med Q8 | Then you take the second exit, and after that you... Wait, I meant the other one. The other one. Then left. |
| transcribe.cpp Vulkan / Nemotron 3.5 Q8 | Then you take the second exit, and after that you I meant the other one, the other one then left |

### Tech Product Names (`product-names.wav`, first 180 chars)

| Configuration | Output |
|---|---|
| sherpa-onnx / Parakeet v2 (2t default) | Welcome to Quirk Quid Quill Inc., where finance meets innovation. Explore diverse offerings from the P3 Quattro, a unique investment portfolio quadrant, to the O3 Omni, a platform … |
| sherpa-onnx / Parakeet v2 (4t) | Welcome to Quirk Quid Quill Inc., where finance meets innovation. Explore diverse offerings from the P3 Quattro, a unique investment portfolio quadrant, to the O3 Omni, a platform … |
| sherpa-onnx / Parakeet v3 (4t) | Welcome to Quirk Quid Quill Inc., where finance meets innovation. Explore diverse offerings from the P3 Quattro, a unique investment portfolio quadrant to the O3 Omni, a platform f… |
| sherpa-onnx / Cohere 2.0 Nano (4t) | `""` |
| sherpa-onnx / Nemotron 3.5 560ms (4t) | Welcome to Quark Quid Inc.  where Finance Meets Innovation Explore diverse offerings from the P three quatro a unique investment portfolio quadrant to the O Three Omni, a platform … |
| sherpa-onnx / Moonshine v2 Base (4t) | Welcome to Cork Quid Quill Inc., where finance meets innovation, delve into unconventional bond markets with our B3 Bond X and our and experience non-standard equity trading with E… |
| transcribe.cpp CPU / Parakeet v2 Q8 | Welcome to QuirkQuidQuill Inc., where finance meets innovation. Explore diverse offerings from the P3 Quattro, a unique investment portfolio quadrant, to the O3 Omni, a platform fo… |
| transcribe.cpp CPU / Parakeet v3 Q8 | Welcome to Quirk Quid Quill Inc., where finance meets innovation. Explore diverse offerings from the P3 Quattro, a unique investment portfolio quadrant, to the O3 Omni, a platform … |
| transcribe.cpp CPU / Cohere 2.0 Nano Q8 | Welcome to Quirk Quid Quill Inc., where finance meets innovation. Explore diverse offerings from the P3 Quattro, a unique investment portfolio quadrant, to the O3 Omni, a platform … |
| transcribe.cpp CPU / Moonshine Streaming Med Q8 | Welcome to Quirk Quirk Quill Inc. We're finance meets innovation. Explore diverse offerings from the P3 Quattro, a unique investment portfolio quadrant to the O3 Omni, a platform f… |
| transcribe.cpp CPU / Nemotron 3.5 Q8 | Welcome to Quirk Quid Inc, where finance meets innovation explore diverse offerings from the P three quatro a unique investment portfolio quadrant to the O three Omni, a platform f… |
| transcribe.cpp Vulkan / Parakeet v2 Q8 | Welcome to QuirkQuidQuill Inc., where finance meets innovation. Explore diverse offerings from the P3 Quattro, a unique investment portfolio quadrant, to the O3 Omni, a platform fo… |
| transcribe.cpp Vulkan / Parakeet v3 Q8 | Welcome to Quirk Quid Quill Inc., where finance meets innovation. Explore diverse offerings from the P3 Quattro, a unique investment portfolio quadrant, to the O3 Omni, a platform … |
| transcribe.cpp Vulkan / Cohere 2.0 Nano Q8 | Welcome to Quirk Quid Quill Inc., where finance meets innovation. Explore diverse offerings from the P3 Quattro, a unique investment portfolio quadrant, to the O3 Omni, a platform … |
| transcribe.cpp Vulkan / Moonshine Streaming Med Q8 | Welcome to Quirk Quirk Quill Inc. We're finance meets innovation. Explore diverse offerings from the P3 Quattro, a unique investment portfolio quadrant to the O3 Omni, a platform f… |
| transcribe.cpp Vulkan / Nemotron 3.5 Q8 | Welcome to Quirk Quid Inc, where finance meets innovation explore diverse offerings from the P three quatro a unique investment portfolio quadrant to the O three Omni, a platform f… |

## 8. Architecture, Configuration & Reproduction

### Local Runtimes

Paseo supports two local speech-to-text runtimes in the same model catalog (`paseo/packages/server/src/server/speech/providers/local/sherpa/model-catalog.ts`):

- **`sherpa-onnx` v2.0.4** (`sherpa-onnx-node` + `native/sherpa/sherpa_shim.cc` for Porffor): ONNX Runtime CPU execution for `.tar.bz2` archives, including offline transducers (Parakeet v2/v3/Small, GigaAM), online streaming transducers (Nemotron 3.5), Moonshine v2, Whisper, SenseVoice, Dolphin, and local TTS (Kokoro, Kitten, Piper).
- **`transcribe.cpp` v0.6.0** (`transcribe-cpp` N-API binding): GGML execution for single-file `.gguf` models (`gguf-*`) with Vulkan, Metal, CUDA, or CPU backends.

### Configuration & Settings

- **Compute device**: Set `features.dictation.stt.device` or `features.voiceMode.stt.device` to `"auto"`, `"gpu"`, or `"cpu"` (default `"auto"`). Override via `PASEO_DICTATION_LOCAL_STT_DEVICE` or `PASEO_VOICE_LOCAL_STT_DEVICE`.
- **Model selection**: Set `features.dictation.stt.model` or `features.voiceMode.stt.model` (override via `PASEO_DICTATION_LOCAL_STT_MODEL` or `PASEO_VOICE_LOCAL_STT_MODEL`).
- **Settings → Voice**: Both TPUI (`native/tpui/src/ui/voice_settings.rs`) and the Paseo app (`paseo/packages/app/src/screens/settings/voice/speech-provider-sheet.tsx`) expose an engine filter (`All` / `sherpa-onnx` / `transcribe.cpp`), a compute device selector (`Auto` / `GPU` / `CPU`), and one-click **Recommended setups** matching the six scenarios in the Executive Summary above.

### Reproducing the Benchmark Lab

```sh
git submodule update --init --checkout native/transcribe-cpp
bun scripts/stt-benchmark-lab.ts
```

The submodule has the audio samples. Without `--checkout`, git skips it (`update = none` in `.gitmodules`).

The harness generates the speed-ramp, SNR-sweep, acoustic-torture, and silence/noise clips with `ffmpeg`, downloads any missing catalog models into `~/.paseo/models/local-speech`, and runs each `(runtime, model, device)` combination in an isolated `node` worker (`scripts/stt-bench-worker.mjs`, required because upstream `transcribe-cpp` N-API finalizers require Node >= 22). Raw JSON metrics are written to `/tmp/stt-bench-lab/results.json`.
