# Transcription Benchmark Lab: `sherpa-onnx` v2.0.4 vs `transcribe.cpp` v0.6.0

## Executive Summary & Recommendations

| Use Case | Best Choice | Why |
|---|---|---|
| **Best Overall (GPU: Vulkan / Metal / CUDA)** | **`transcribe.cpp` + Cohere Transcribe 2.0 Nano (`gguf-cohere-transcribe-2.0-nano-q8`)** | **0.0% WER** across all stress tests (clean, `0.75x`–`2.25x` speed, `+20` to `-5 dB` noise, bandpass/reverb/quiet/clipped/combo), **49 ms** / 11 s (**225x RT**), **230 ms** / 56 s (**244x RT**), **405 MB** RSS, word timestamps, auto-detected **14 languages** (incl. CJK; beat Nemotron on JA/ZH). |
| **Fastest English-Only (GPU)** | **`transcribe.cpp` + Parakeet v2 (`gguf-parakeet-tdt-0.6b-v2-q8`)** | **0.0% WER** down to `-5 dB` noise and `2.25x` speed, **45 ms** / 11 s (**245x RT**), **83 ms** / 35.3 s, lowest RSS (**346 MB**). |
| **Best English-Only (CPU-Only)** | **`sherpa-onnx` + Parakeet v2 (`parakeet-tdt-0.6b-v2-int8`)** | **0.0% WER** across all stress tests, **763–966 ms** warm (**11–14x RT**) on CPU (~2.5–3x faster than `transcribe.cpp` CPU; slower cold load: 2.3–3.0 s vs 588 ms). |
| **Fastest Lightweight CPU / Cold-Start** | **`transcribe.cpp` + Moonshine Streaming Medium (`gguf-moonshine-streaming-medium-q8`)** | **31 ms** cold load (mmap), **614 ms** warm CPU (**17.9x RT**), **92 ms** Vulkan (**119x RT**), 296 MB download. Weaker in noise (`13.6%` WER @ `0 dB`, `18.2%` combo). |
| **Best European Multilingual (CPU-Only)** | **`sherpa-onnx` + Parakeet v3 (`parakeet-tdt-0.6b-v3-int8`)** | **602 ms** warm (**18.3x RT**) CPU, 25 European languages (no CJK), near-0% WER across stress tests. |
| **True Streaming Multilingual (40 locales)** | **`transcribe.cpp` + Nemotron 3.5 (`gguf-nemotron-3.5-asr-streaming-0.6b-q8`)** | **5.5x faster on CPU** than `sherpa-onnx` Nemotron (810 vs 4,418 ms), **28x RT** Vulkan. Weaker in noise (`18–27%` WER @ `0 dB`), lacks numeric ITN (`"P three quatro"` vs `"P3 Quattro"`). |

### Key Findings

1. **Vulkan GPU (`transcribe.cpp`):** On RX 7900 XTX, **15–21x faster** than `sherpa-onnx` CPU on Parakeet v2 (45 vs 763–966 ms), **4.7x less RSS** (346 vs 1,629 MB), **8x faster load** (288 vs 2,339 ms).
2. **Offline vs streaming in noise:** Parakeet v2 and Cohere 2.0 Nano held **0.0% WER** to `-5 dB` pink noise, `2.25x` speed, and 4-way combo (`1.4x` + `+10 dB` + reverb + BT bandpass); streaming models (Nemotron 3.5, Moonshine Streaming Med) degraded past `+5 dB` (`13.6%–45.5%` WER).
3. **Zero hallucinations:** Every working config returned `""` on 8 s silence and 15 s ambient noise.
4. **Upstream `sherpa-onnx` v2.0.4 Cohere bug:** `sherpa-onnx-node@2.0.4` throws `Got invalid dimensions for input: in_n_layer_self_k_cache for index 4: Got 0 Expected 128` on `sherpa-onnx-cohere-transcribe-2.0-nano-int8` and returns `""`; use `gguf-cohere-transcribe-2.0-nano-q8` instead.

## Test Environment & Methodology

- **Host:** AMD Ryzen 9 9950X (16C/32T), AMD Radeon RX 7900 XTX 24 GB (Vulkan 1.4.370 / RADV NAVI31).
- **Runtimes:** `sherpa-onnx-node` **v2.0.4** (ONNX Runtime CPU); `transcribe-cpp` **v0.6.0** (GGML CPU & Vulkan0 GPU).
- **Isolation:** Fresh Node.js subprocess per `(runtime, model, device)` for cold load time and Peak RSS (`VmHWM`).
- **Scoring:** Case/punctuation-normalized **WER** across clean speech, pitch-preserving speed ramps (`0.75x`–`2.25x`), pink-noise SNR sweeps (`+20` to `-5 dB`), acoustic torture, silence/noise checks, and multilingual auto-detection.

## 1. Overall Head-to-Head Summary

All 16 configs returned `""` on 8 s silence and 15 s pure noise.

| Configuration | Load | JFK Warm | JFK xRT | Dots 35s | Clean WER | Speed WER (0.75–2.0x) | Noise WER (20–0dB) | Torture WER | Stream TTFT | Peak RSS |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| **sherpa-onnx / Parakeet v2 (2t default)** | 2339 ms | 966 ms | 11.4x | 3501 ms | 0.0% | 0.0% | 0.0% | 0.0% | - | 1629 MB |
| **sherpa-onnx / Parakeet v2 (4t)** | 2989 ms | 763 ms | 14.4x | 3889 ms | 0.0% | 0.0% | 0.0% | 0.0% | - | 1617 MB |
| **sherpa-onnx / Parakeet v3 (4t)** | 5442 ms | 602 ms | 18.3x | 2713 ms | 0.0% | 0.0% | 0.0% | 0.9% | - | 1645 MB |
| **sherpa-onnx / Cohere 2.0 Nano (4t)** | 6529 ms | 8 ms | 1387.0x | 64 ms | 100.0% | 100.0% | 100.0% | 100.0% | - | 1312 MB |
| **sherpa-onnx / Nemotron 3.5 560ms (4t)** | 6055 ms | 4418 ms | 2.5x | 9001 ms | 3.5% | 0.0% | 9.1% | 4.5% | 372 ms | 1223 MB |
| **sherpa-onnx / Moonshine v2 Base (4t)** | 1744 ms | 776 ms | 14.2x | 5268 ms | 1.3% | 1.8% | 9.1% | 6.4% | - | 934 MB |
| **transcribe.cpp CPU / Parakeet v2 Q8** | 588 ms | 2281 ms | 4.8x | 1990 ms | 0.0% | 0.0% | 0.0% | 0.0% | - | 1495 MB |
| **transcribe.cpp CPU / Parakeet v3 Q8** | 904 ms | 1621 ms | 6.8x | 8096 ms | 1.8% | 0.0% | 0.0% | 0.0% | - | 1555 MB |
| **transcribe.cpp CPU / Cohere 2.0 Nano Q8** | 162 ms | 2611 ms | 4.2x | 3056 ms | 0.0% | 0.0% | 0.0% | 0.0% | - | 1227 MB |
| **transcribe.cpp CPU / Moonshine Streaming Med Q8** | 31 ms | 614 ms | 17.9x | 3787 ms | 3.5% | 0.9% | 5.7% | 3.6% | - | 1147 MB |
| **transcribe.cpp CPU / Nemotron 3.5 Q8** | 480 ms | 810 ms | 13.6x | 2122 ms | 3.5% | 0.0% | 10.2% | 5.5% | - | 1599 MB |
| **transcribe.cpp Vulkan / Parakeet v2 Q8** | 288 ms | 45 ms | 245.0x | 83 ms | 0.0% | 0.0% | 0.0% | 0.0% | - | 346 MB |
| **transcribe.cpp Vulkan / Parakeet v3 Q8** | 281 ms | 120 ms | 91.4x | 248 ms | 1.8% | 0.0% | 0.0% | 0.0% | - | 356 MB |
| **transcribe.cpp Vulkan / Cohere 2.0 Nano Q8** | 326 ms | 49 ms | 224.6x | 155 ms | 0.0% | 0.0% | 0.0% | 0.0% | - | 405 MB |
| **transcribe.cpp Vulkan / Moonshine Streaming Med Q8** | 148 ms | 92 ms | 119.4x | 475 ms | 3.5% | 0.9% | 5.7% | 3.6% | - | 473 MB |
| **transcribe.cpp Vulkan / Nemotron 3.5 Q8** | 402 ms | 392 ms | 28.0x | 1703 ms | 3.5% | 0.0% | 12.5% | 2.7% | - | 394 MB |

## 2. Gradual Speed Ramp (WER on JFK 11s, Pitch-Preserving `atempo`)

| Configuration | 0.75x | 1.00x (Clean) | 1.25x | 1.50x | 1.75x | 2.00x | 2.25x |
|---|---:|---:|---:|---:|---:|---:|---:|
| sherpa-onnx / Parakeet v2 (2t, 4t) & v3 (4t); transcribe.cpp CPU & Vulkan / Parakeet v2, v3 & Cohere 2.0 Nano Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| sherpa-onnx / Cohere 2.0 Nano (4t) | 100.0% | 100.0% | 100.0% | 100.0% | 100.0% | 100.0% | 100.0% |
| sherpa-onnx / Nemotron 3.5 560ms (4t) | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 13.6% |
| sherpa-onnx / Moonshine v2 Base (4t) | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 9.1% | 4.5% |
| transcribe.cpp CPU & Vulkan / Moonshine Streaming Med Q8 | 0.0% | 0.0% | 0.0% | 4.5% | 0.0% | 0.0% | 18.2% |
| transcribe.cpp CPU & Vulkan / Nemotron 3.5 Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 9.1% |

## 3. Pink-Noise SNR Sweep (WER on JFK 11s)

| Configuration | Clean | +20 dB | +10 dB | +5 dB | 0 dB | -5 dB |
|---|---:|---:|---:|---:|---:|---:|
| sherpa-onnx / Parakeet v2 (2t, 4t); transcribe.cpp CPU & Vulkan / Parakeet v2, v3 & Cohere 2.0 Nano Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| sherpa-onnx / Parakeet v3 (4t) | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 13.6% |
| sherpa-onnx / Cohere 2.0 Nano (4t) | 100.0% | 100.0% | 100.0% | 100.0% | 100.0% | 100.0% |
| sherpa-onnx / Nemotron 3.5 560ms (4t) | 0.0% | 4.5% | 4.5% | 9.1% | 18.2% | 68.2% |
| sherpa-onnx / Moonshine v2 Base (4t) | 0.0% | 0.0% | 0.0% | 0.0% | 36.4% | 36.4% |
| transcribe.cpp CPU & Vulkan / Moonshine Streaming Med Q8 | 0.0% | 0.0% | 0.0% | 9.1% | 13.6% | 18.2% |
| transcribe.cpp CPU / Nemotron 3.5 Q8 | 0.0% | 4.5% | 9.1% | 9.1% | 18.2% | 45.5% |
| transcribe.cpp Vulkan / Nemotron 3.5 Q8 | 0.0% | 4.5% | 9.1% | 9.1% | 27.3% | 45.5% |

## 4. Acoustic Torture & Hallucination Gate

All 16 configs returned `""` on 8 s silence and 15 s pure noise.

| Configuration | BT Bandpass | Room Reverb | Quiet (-24dB) | Clipped (+18dB) | Combo (1.4x+10dB+Rev+BT) |
|---|---:|---:|---:|---:|---:|
| sherpa-onnx / Parakeet v2 (2t, 4t); transcribe.cpp CPU & Vulkan / Parakeet v2, v3 & Cohere 2.0 Nano Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| sherpa-onnx / Parakeet v3 (4t) | 0.0% | 0.0% | 0.0% | 0.0% | 4.5% |
| sherpa-onnx / Cohere 2.0 Nano (4t) | 100.0% | 100.0% | 100.0% | 100.0% | 100.0% |
| sherpa-onnx / Nemotron 3.5 560ms (4t) | 0.0% | 0.0% | 4.5% | 0.0% | 18.2% |
| sherpa-onnx / Moonshine v2 Base (4t) | 0.0% | 4.5% | 0.0% | 4.5% | 22.7% |
| transcribe.cpp CPU & Vulkan / Moonshine Streaming Med Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 18.2% |
| transcribe.cpp CPU / Nemotron 3.5 Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 27.3% |
| transcribe.cpp Vulkan / Nemotron 3.5 Q8 | 0.0% | 0.0% | 0.0% | 0.0% | 13.6% |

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

Rows group identical outputs (`sherpa-onnx` rows use 4t; `sherpa-onnx / Cohere 2.0 Nano (4t)` returned `""` on all 5 clips: 8 ms DE/ES/JA/ZH, 9 ms FR).

### German (`fleurs-de.wav`)

| Configurations (Latency) | Output |
|---|---|
| sherpa-onnx / Parakeet v3 (1237 ms) | Er griff auch alles an, was ins Wasser kam: Selbst ein großer Dinosaurier wie der T Rex war ihm nicht gewachsen. |
| sherpa-onnx / Nemotron 3.5 560ms (3637 ms) | Er griff auch alles an, was ins Wasser kam.  Selbst ein großer Dinosaurier wie der T-Rex war ihm nicht gewachsen |
| transcribe.cpp / Parakeet v3 Q8 (CPU 617 ms, Vulkan 102 ms) | Er griff auch alles an, was ins Wasser kam: Selbst ein großer Dinosaurier wie der T-Rex war ihm nicht gewachsen. |
| transcribe.cpp / Cohere 2.0 Nano Q8 (CPU 365 ms, Vulkan 52 ms); Nemotron 3.5 Q8 (CPU 577 ms, Vulkan 250 ms) | Er griff auch alles an, was ins Wasser kam. Selbst ein großer Dinosaurier wie der T-Rex war ihm nicht gewachsen. |

### Spanish (`fleurs-es.wav`)

| Configurations (Latency) | Output |
|---|---|
| sherpa-onnx / Parakeet v3 (1539 ms); transcribe.cpp / Parakeet v3 Q8 (CPU 531 ms, Vulkan 122 ms) | Fue tanta la cantidad de gente que se concentró que no todos pudieron acceder al funeral en la plaza de San Pedro. |
| sherpa-onnx / Nemotron 3.5 560ms (2616 ms) | Fue tanta la cantidad de gente que se concentró que no todos pudieron acceder al funeral en la Plaza de San Pedro |
| transcribe.cpp / Cohere 2.0 Nano Q8 (CPU 443 ms, Vulkan 58 ms); Nemotron 3.5 Q8 (CPU 504 ms, Vulkan 237 ms) | Fue tanta la cantidad de gente que se concentró que no todos pudieron acceder al funeral en la Plaza de San Pedro. |

### French (`fleurs-fr.wav`)

| Configurations (Latency) | Output |
|---|---|
| sherpa-onnx / Parakeet v3 (1151 ms); transcribe.cpp / Parakeet v3 Q8 (CPU 482 ms, Vulkan 140 ms); Cohere 2.0 Nano Q8 (CPU 622 ms, Vulkan 51 ms) | L'accident a eu lieu en terrain montagneux, et il semblerait que cela ait été causé par un incendie malveillant. |
| sherpa-onnx / Nemotron 3.5 560ms (2411 ms) | L'accident a eu lieu en terrain montagneux, et il semblerait que cela ait été causé par un incendie malveillant |
| transcribe.cpp / Nemotron 3.5 Q8 (CPU 613 ms, Vulkan 219 ms) | L'accident a eu lieu en terrain montagneux et il semblerait que cela ait été causé par un incendie malveillant. |

### Japanese (`fleurs-ja.wav`)

| Configurations (Latency) | Output |
|---|---|
| sherpa-onnx / Parakeet v3 (1730 ms) | Intannet today tiktaj tik kampjok sen zakon u sorrak Genghiski u nož. |
| sherpa-onnx / Nemotron 3.5 560ms (3618 ms) | インターネットで敵体的環境コースについて検索するとおそらく現地企業の住所が出てくるでしょう |
| transcribe.cpp / Parakeet v3 Q8 (CPU 537 ms, Vulkan 126 ms) | Intannetodektaj tik kankjok sen citi Kensak Suratok u soraki nožiršad show. |
| transcribe.cpp / Cohere 2.0 Nano Q8 (CPU 461 ms, Vulkan 58 ms) | インターネットで敵対的環境コースについて検索すると、おそらく現地企業の住所が出てくるでしょう。 |
| transcribe.cpp / Nemotron 3.5 Q8 (CPU 429 ms, Vulkan 239 ms) | インターネットで敵体的環境コースについて検索すると、おそらく現地企業の住所が出てくるでしょう。 |

### Mandarin (`fleurs-zh.wav`)

| Configurations (Latency) | Output |
|---|---|
| sherpa-onnx / Parakeet v3 (2995 ms) | Tobin bus gobierne, pjang djezue y se simple cache. |
| sherpa-onnx / Nemotron 3.5 560ms (5088 ms) | 这并不是告别, 这是一个偏章的结束, 也是新偏章的开始 |
| transcribe.cpp CPU / Parakeet v3 Q8 (415 ms) | Tirbin bus gab, to see the pjunjana jesh, yes pijn jana cache. |
| transcribe.cpp Vulkan / Parakeet v3 Q8 (126 ms) | Tiring bus goblje, to see the pjunjana jesh, yes pijn jana cache. |
| transcribe.cpp / Cohere 2.0 Nano Q8 (CPU 439 ms, Vulkan 49 ms) | 这并不是告别-这是一个篇章的结束-也是新篇章的开始。 |
| transcribe.cpp / Nemotron 3.5 Q8 (CPU 444 ms, Vulkan 197 ms) | 这并不是告别, 这是一个偏章的结束, 也是新偏章的开始。 |

## 7. Qualitative Stress Samples

Rows group identical outputs (`sherpa-onnx / Cohere 2.0 Nano (4t)` returned `""` on all 4 clips).

### Combo Torture (`1.4x` + `+10 dB` Noise + Reverb + Bluetooth Bandpass)

| Configurations | Output |
|---|---|
| sherpa-onnx / Parakeet v2 (2t, 4t); transcribe.cpp CPU & Vulkan / Cohere 2.0 Nano Q8 | And so, my fellow Americans, ask not what your country can do for you, ask what you can do for your country. |
| sherpa-onnx / Parakeet v3 (4t) | And so will my fellow Americans. Ask not what your country can do for you, ask what you can do for your country. |
| sherpa-onnx / Nemotron 3.5 560ms (4t) | And Solike Lower ask not what your country can do for you ask what you can do for your country |
| sherpa-onnx / Moonshine v2 Base (4t) | And so will I, fellow nerds. And not what your country can do for you, and what you can do for your country. |
| transcribe.cpp CPU & Vulkan / Parakeet v2 Q8 | And so, my fellow Americans, ask not what your country can do for you. Ask what you can do for your country. |
| transcribe.cpp CPU & Vulkan / Parakeet v3 Q8 | And so my fellow Americans, ask not what your country can do for you, ask what you can do for your country. |
| transcribe.cpp CPU & Vulkan / Moonshine Streaming Med Q8 | And so will I, fellow Americans. And not what your country can do for you and what you can do for your country. |
| transcribe.cpp CPU / Nemotron 3.5 Q8 | And so I fell in earth as not what your country can do for you as what you can do for your country. |
| transcribe.cpp Vulkan / Nemotron 3.5 Q8 | And so my earth ask not what your country can do for you as what you can do for your country. |

### 0 dB Pink Noise (Noise Equal to Voice)

| Configurations | Output |
|---|---|
| sherpa-onnx / Parakeet v2 (2t, 4t) & v3 (4t); transcribe.cpp CPU & Vulkan / Parakeet v2, v3 & Cohere 2.0 Nano Q8 | And so, my fellow Americans, ask not what your country can do for you, ask what you can do for your country. |
| sherpa-onnx / Nemotron 3.5 560ms (4t) | And so my fellow America as not your country can do for you as what you can do for your country |
| sherpa-onnx / Moonshine v2 Base (4t) | And so my governor asked, "Sot, what your country is going to do for you, and what you can do for your country." |
| transcribe.cpp CPU & Vulkan / Moonshine Streaming Med Q8 | And so, my fellow Americans, as such, what your country can do for you, as what you can do for your country, |
| transcribe.cpp CPU / Nemotron 3.5 Q8 | And so my fellow on there as not what your country can do for you as what you can do for your country. |
| transcribe.cpp Vulkan / Nemotron 3.5 Q8 | And so my fellow on there as not what we can do for you as what you can do for your country. |

### Real Street Ambience (`sava-speech.wav`, 22.9s)

| Configurations | Output |
|---|---|
| sherpa-onnx / Parakeet v2 (2t, 4t) | Then you take the second exit, and after that, you meant the other one. The other one. Then left. |
| sherpa-onnx / Parakeet v3 (4t) | Then you take the second exit and after that you Wait, I meant the other one. The other one. Then left. |
| sherpa-onnx / Nemotron 3.5 560ms (4t) | Then you take the second exit, and after that you meant the other one, the other one then left |
| sherpa-onnx / Moonshine v2 Base (4t) | Then you take the second exit and after that you have the other one the other one then left |
| transcribe.cpp CPU & Vulkan / Parakeet v2 Q8 | Then you take the second exit, and after that, wait, I meant the other one. The other one, then left. |
| transcribe.cpp CPU & Vulkan / Parakeet v3 Q8 | Then you take the second exit, and after that you wait, I meant the other one. The other one. Then left. |
| transcribe.cpp CPU & Vulkan / Cohere 2.0 Nano Q8 | Then you take the second exit, and after that, you wait. I meant the other one. The other one, then left. |
| transcribe.cpp CPU & Vulkan / Moonshine Streaming Med Q8 | Then you take the second exit, and after that you... Wait, I meant the other one. The other one. Then left. |
| transcribe.cpp CPU & Vulkan / Nemotron 3.5 Q8 | Then you take the second exit, and after that you I meant the other one, the other one then left |

### Tech Product Names (`product-names.wav`, first 180 chars)

| Configurations | Output |
|---|---|
| sherpa-onnx / Parakeet v2 (2t, 4t); transcribe.cpp CPU & Vulkan / Parakeet v3 & Cohere 2.0 Nano Q8 | Welcome to Quirk Quid Quill Inc., where finance meets innovation. Explore diverse offerings from the P3 Quattro, a unique investment portfolio quadrant, to the O3 Omni, a platform … |
| sherpa-onnx / Parakeet v3 (4t) | Welcome to Quirk Quid Quill Inc., where finance meets innovation. Explore diverse offerings from the P3 Quattro, a unique investment portfolio quadrant to the O3 Omni, a platform f… |
| sherpa-onnx / Nemotron 3.5 560ms (4t) | Welcome to Quark Quid Inc.  where Finance Meets Innovation Explore diverse offerings from the P three quatro a unique investment portfolio quadrant to the O Three Omni, a platform … |
| sherpa-onnx / Moonshine v2 Base (4t) | Welcome to Cork Quid Quill Inc., where finance meets innovation, delve into unconventional bond markets with our B3 Bond X and our and experience non-standard equity trading with E… |
| transcribe.cpp CPU & Vulkan / Parakeet v2 Q8 | Welcome to QuirkQuidQuill Inc., where finance meets innovation. Explore diverse offerings from the P3 Quattro, a unique investment portfolio quadrant, to the O3 Omni, a platform fo… |
| transcribe.cpp CPU & Vulkan / Moonshine Streaming Med Q8 | Welcome to Quirk Quirk Quill Inc. We're finance meets innovation. Explore diverse offerings from the P3 Quattro, a unique investment portfolio quadrant to the O3 Omni, a platform f… |
| transcribe.cpp CPU & Vulkan / Nemotron 3.5 Q8 | Welcome to Quirk Quid Inc, where finance meets innovation explore diverse offerings from the P three quatro a unique investment portfolio quadrant to the O three Omni, a platform f… |

## 8. Architecture, Configuration & Reproduction

### Local Runtimes

Unified catalog: `paseo/packages/server/src/server/speech/providers/local/sherpa/model-catalog.ts`:

- **`sherpa-onnx` v2.0.4** (`sherpa-onnx-node`, `native/sherpa/sherpa_shim.cc` for Porffor): ONNX Runtime CPU for `.tar.bz2` archives: offline transducers (Parakeet v2/v3/Small, GigaAM), online streaming (Nemotron 3.5), Moonshine v2, Whisper, SenseVoice, Dolphin, and TTS (Kokoro, Kitten, Piper).
- **`transcribe.cpp` v0.6.0** (`transcribe-cpp` N-API): GGML for single-file `.gguf` models (`gguf-*`) on Vulkan, Metal, CUDA, or CPU.

### Configuration & Settings

- **Device:** `features.{dictation,voiceMode}.stt.device` (`"auto"` default, `"gpu"`, `"cpu"`); env overrides `PASEO_{DICTATION,VOICE}_LOCAL_STT_DEVICE`.
- **Model:** `features.{dictation,voiceMode}.stt.model`; env overrides `PASEO_{DICTATION,VOICE}_LOCAL_STT_MODEL`.
- **Settings → Voice:** TPUI (`native/tpui/src/ui/voice_settings.rs`) and Paseo app (`paseo/packages/app/src/screens/settings/voice/speech-provider-sheet.tsx`) expose engine filter (`All`/`sherpa-onnx`/`transcribe.cpp`), compute device (`Auto`/`GPU`/`CPU`), and one-click **Recommended setups** matching the Executive Summary.

### Reproducing the Benchmark Lab

```sh
bun scripts/stt-benchmark-lab.ts
```

Downloads `transcribe.cpp` v0.6.0 audio samples into `~/.cache/turbopaseo/stt-samples` (SHA-256 verified), generates stress clips via `ffmpeg`, downloads missing models to `~/.paseo/models/local-speech`, runs isolated Node workers (`scripts/stt-bench-worker.mjs`; `transcribe-cpp` N-API finalizers require Node >= 22), and writes `/tmp/stt-bench-lab/results.json`.
