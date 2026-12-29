# Transcription Benchmark Lab: `sherpa-onnx` v2.0.4 vs `transcribe.cpp` v0.6.0

## Executive Summary & Recommendations

Latency is warm, for 11 s of speech unless noted; RT is multiples of real time.

| Use Case | Best Choice | Why |
|---|---|---|
| **Best Overall (GPU: Vulkan / Metal / CUDA)** | **`transcribe.cpp` + Cohere Transcribe 2.0 Nano (`gguf-cohere-transcribe-2.0-nano-q8`)** | **0.0% WER** in all stress tests, **49 ms** (**225x RT**), **230 ms** / 56 s, **405 MB** RSS, word timestamps, **14 languages** auto-detected (incl. CJK; beat Nemotron on JA/ZH) |
| **Fastest English-Only (GPU)** | **`transcribe.cpp` + Parakeet v2 (`gguf-parakeet-tdt-0.6b-v2-q8`)** | **0.0% WER** in all stress tests, **45 ms** (**245x RT**), **83 ms** / 35.3 s, lowest RSS (**346 MB**) |
| **Best English-Only (CPU-Only)** | **`sherpa-onnx` + Parakeet v2 (`parakeet-tdt-0.6b-v2-int8`)** | **0.0% WER** in all stress tests, **763–966 ms** (**11–14x RT**), ~2.5–3x faster than `transcribe.cpp` CPU but slower to load (2.3–3.0 s vs 588 ms) |
| **Fastest Lightweight CPU / Cold-Start** | **`transcribe.cpp` + Moonshine Streaming Medium (`gguf-moonshine-streaming-medium-q8`)** | **31 ms** cold load (mmap), **614 ms** CPU (**17.9x RT**), **92 ms** Vulkan (**119x RT**), 296 MB download. Weaker in noise |
| **Best European Multilingual (CPU-Only)** | **`sherpa-onnx` + Parakeet v3 (`parakeet-tdt-0.6b-v3-int8`)** | **602 ms** (**18.3x RT**), 25 European languages (no CJK), near-0% WER in stress tests |
| **True Streaming Multilingual (40 locales)** | **`transcribe.cpp` + Nemotron 3.5 (`gguf-nemotron-3.5-asr-streaming-0.6b-q8`)** | **5.5x faster on CPU** than in `sherpa-onnx` (810 vs 4,418 ms), **28x RT** Vulkan. Weaker in noise, no numeric ITN (`"P three quatro"` vs `"P3 Quattro"`) |

### Key Findings

1. **Vulkan GPU:** On RX 7900 XTX, `transcribe.cpp` is **15–21x faster** than `sherpa-onnx` CPU on Parakeet v2, with **4.7x less RSS** and **8x faster load**.
2. **Noise:** Offline Parakeet v2 and Cohere 2.0 Nano held **0.0% WER** to `-5 dB` pink noise, `2.25x` speed and the 4-way combo; streaming Nemotron 3.5 and Moonshine degraded past `+5 dB`.
3. **Zero hallucinations:** All 16 configs returned `""` on 8 s silence and 15 s pure or ambient noise.
4. **`sherpa-onnx` v2.0.4 Cohere bug:** `sherpa-onnx-node@2.0.4` throws `Got invalid dimensions for input: in_n_layer_self_k_cache for index 4: Got 0 Expected 128` on `sherpa-onnx-cohere-transcribe-2.0-nano-int8` and returns `""` (100% WER everywhere, so later tables omit it). Use `gguf-cohere-transcribe-2.0-nano-q8`.

## Test Environment & Methodology

- **Host:** AMD Ryzen 9 9950X (16C/32T), AMD Radeon RX 7900 XTX 24 GB (Vulkan 1.4.370 / RADV NAVI31).
- **Runtimes:** `sherpa-onnx-node` **v2.0.4** (ONNX Runtime CPU); `transcribe-cpp` **v0.6.0** (GGML CPU & Vulkan0 GPU).
- **Isolation:** Fresh Node.js subprocess per `(runtime, model, device)` for cold load and Peak RSS (`VmHWM`).
- **Scoring:** Case/punctuation-normalized **WER** on clean speech, pitch-preserving speeds, pink noise, acoustic torture, silence/noise and multilingual auto-detection.

In the tables below, **S** is `sherpa-onnx` (4 threads unless marked `2t`, its default), **C** and **V** are `transcribe.cpp` on CPU and Vulkan with Q8 models. PK2, PK3: Parakeet v2, v3. CO: Cohere 2.0 Nano. NE: Nemotron 3.5 (S: 560 ms steps). MS: Moonshine Streaming Medium. MB: Moonshine v2 Base.

## 1. Overall Head-to-Head Summary

WER in percent; latency is in [section 5](#5-latency-scaling-short-36s---medium-11s---long-353s---tech-561s).

| Configuration | Load (ms) | RSS (MB) | Clean | Speed (0.75–2.0x) | Noise (20–0dB) | Torture |
|---|---:|---:|---:|---:|---:|---:|
| S PK2 2t | 2339 | 1629 | 0.0 | 0.0 | 0.0 | 0.0 |
| S PK2 | 2989 | 1617 | 0.0 | 0.0 | 0.0 | 0.0 |
| S PK3 | 5442 | 1645 | 0.0 | 0.0 | 0.0 | 0.9 |
| S CO (broken) | 6529 | 1312 | 100.0 | 100.0 | 100.0 | 100.0 |
| S NE | 6055 | 1223 | 3.5 | 0.0 | 9.1 | 4.5 |
| S MB | 1744 | 934 | 1.3 | 1.8 | 9.1 | 6.4 |
| C PK2 | 588 | 1495 | 0.0 | 0.0 | 0.0 | 0.0 |
| C PK3 | 904 | 1555 | 1.8 | 0.0 | 0.0 | 0.0 |
| C CO | 162 | 1227 | 0.0 | 0.0 | 0.0 | 0.0 |
| C MS | 31 | 1147 | 3.5 | 0.9 | 5.7 | 3.6 |
| C NE | 480 | 1599 | 3.5 | 0.0 | 10.2 | 5.5 |
| V PK2 | 288 | 346 | 0.0 | 0.0 | 0.0 | 0.0 |
| V PK3 | 281 | 356 | 1.8 | 0.0 | 0.0 | 0.0 |
| V CO | 326 | 405 | 0.0 | 0.0 | 0.0 | 0.0 |
| V MS | 148 | 473 | 3.5 | 0.9 | 5.7 | 3.6 |
| V NE | 402 | 394 | 3.5 | 0.0 | 12.5 | 2.7 |

S NE had a streaming TTFT of 372 ms.

## 2. Gradual Speed Ramp (WER on JFK 11s, Pitch-Preserving `atempo`)

0.0% at 0.75x, 1.00x, 1.25x, 1.50x, 1.75x, 2.00x and 2.25x, except:

- S NE: 13.6% at 2.25x
- S MB: 9.1% at 2.00x, 4.5% at 2.25x
- C, V MS: 4.5% at 1.50x, 18.2% at 2.25x
- C, V NE: 9.1% at 2.25x

## 3. Pink-Noise SNR Sweep (WER on JFK 11s)

0.0% throughout for PK2, V/C PK3 and CO. Others, in percent (all 0.0 clean):

| Configuration | +20 dB | +10 dB | +5 dB | 0 dB | -5 dB |
|---|---:|---:|---:|---:|---:|
| S PK3 | 0.0 | 0.0 | 0.0 | 0.0 | 13.6 |
| S NE | 4.5 | 4.5 | 9.1 | 18.2 | 68.2 |
| S MB | 0.0 | 0.0 | 0.0 | 36.4 | 36.4 |
| C, V MS | 0.0 | 0.0 | 9.1 | 13.6 | 18.2 |
| C NE | 4.5 | 9.1 | 9.1 | 18.2 | 45.5 |
| V NE | 4.5 | 9.1 | 9.1 | 27.3 | 45.5 |

## 4. Acoustic Torture & Hallucination Gate

Bluetooth bandpass, room reverb, quiet (-24dB), clipped (+18dB) and a combo (1.4x, +10dB, reverb, bandpass). 0.0% except:

- Combo: S PK3 4.5%, S NE 18.2%, S MB 22.7%, C and V MS 18.2%, C NE 27.3%, V NE 13.6%
- S NE: 4.5% quiet
- S MB: 4.5% reverb, 4.5% clipped

## 5. Latency Scaling (Short 3.6s -> Medium 11s -> Long 35.3s -> Tech 56.1s)

Milliseconds; cold is the first run:

| Configuration | Cold 11s | Warm 3.6s | Warm 11.0s | Warm 35.3s | Warm 56.1s |
|---|---:|---:|---:|---:|---:|
| S PK2 2t | 845 | 304 | 966 | 3501 | 5751 |
| S PK2 | 618 | 423 | 763 | 3889 | 8714 |
| S PK3 | 798 | 643 | 602 | 2713 | 5893 |
| S CO (broken) | 8 | 5 | 8 | 64 | 89 |
| S NE | 4055 | 890 | 4418 | 9001 | 12803 |
| S MB | 626 | 203 | 776 | 5268 | 5751 |
| C PK2 | 897 | 131 | 2281 | 1990 | 8221 |
| C PK3 | 1999 | 249 | 1621 | 8096 | 2983 |
| C CO | 1406 | 236 | 2611 | 3056 | 4187 |
| C MS | 704 | 188 | 614 | 3787 | 4233 |
| C NE | 871 | 230 | 810 | 2122 | 3712 |
| V PK2 | 166 | 33 | 45 | 83 | 264 |
| V PK3 | 106 | 40 | 120 | 248 | 459 |
| V CO | 190 | 27 | 49 | 155 | 230 |
| V MS | 244 | 31 | 92 | 475 | 630 |
| V NE | 249 | 389 | 392 | 1703 | 8085 |

## 6. Multilingual Auto-Detection Sample Outputs (No Language Hint)

Latency (ms) per clip:

| Configuration | DE | ES | FR | JA | ZH |
|---|---:|---:|---:|---:|---:|
| S PK3 | 1237 | 1539 | 1151 | 1730 | 2995 |
| S NE | 3637 | 2616 | 2411 | 3618 | 5088 |
| C PK3 | 617 | 531 | 482 | 537 | 415 |
| V PK3 | 102 | 122 | 140 | 126 | 126 |
| C CO | 365 | 443 | 622 | 461 | 439 |
| V CO | 52 | 58 | 51 | 58 | 49 |
| C NE | 577 | 504 | 613 | 429 | 444 |
| V NE | 250 | 237 | 219 | 239 | 197 |

S CO returned `""` in 8 ms (FR 9 ms).

### German (`fleurs-de.wav`)

> Er griff auch alles an, was ins Wasser kam. Selbst ein großer Dinosaurier wie der T-Rex war ihm nicht gewachsen.

CO, C/V NE. PK3 writes "kam:", S PK3 also "T Rex". S NE doubles the space after "kam." and lacks the final period.

### Spanish (`fleurs-es.wav`)

> Fue tanta la cantidad de gente que se concentró que no todos pudieron acceder al funeral en la Plaza de San Pedro.

CO, C/V NE. PK3 writes "plaza"; S NE lacks the final period.

### French (`fleurs-fr.wav`)

> L'accident a eu lieu en terrain montagneux, et il semblerait que cela ait été causé par un incendie malveillant.

PK3, CO. S NE lacks the final period; C/V NE lacks the comma.

### Japanese (`fleurs-ja.wav`)

- CO: インターネットで敵対的環境コースについて検索すると、おそらく現地企業の住所が出てくるでしょう。
- C/V NE: the same with 敵体的. S NE: also without 、 and 。
- S PK3: Intannet today tiktaj tik kampjok sen zakon u sorrak Genghiski u nož.
- C/V PK3: Intannetodektaj tik kankjok sen citi Kensak Suratok u soraki nožiršad show.

### Mandarin (`fleurs-zh.wav`)

- CO: 这并不是告别-这是一个篇章的结束-也是新篇章的开始。
- C/V NE: 这并不是告别, 这是一个偏章的结束, 也是新偏章的开始。 S NE: the same without 。
- S PK3: Tobin bus gobierne, pjang djezue y se simple cache.
- C PK3: Tirbin bus gab, to see the pjunjana jesh, yes pijn jana cache. V PK3: the same starting "Tiring bus goblje".

## 7. Qualitative Stress Samples

Configurations cover C and V unless one is named. S CO returned `""` on all 4 clips.

### Combo Torture (`1.4x` + `+10 dB` Noise + Reverb + Bluetooth Bandpass)

- S PK2 (2t, 4t), CO: And so, my fellow Americans, ask not what your country can do for you, ask what you can do for your country.
- C/V PK2: the same with "for you. Ask". C/V PK3: the same without the first comma.
- S PK3: And so will my fellow Americans. Ask not what your country can do for you, ask what you can do for your country.
- S NE: And Solike Lower ask not what your country can do for you ask what you can do for your country
- S MB: And so will I, fellow nerds. And not what your country can do for you, and what you can do for your country.
- MS: And so will I, fellow Americans. And not what your country can do for you and what you can do for your country.
- C NE: And so I fell in earth as not what your country can do for you as what you can do for your country.
- V NE: And so my earth ask not what your country can do for you as what you can do for your country.

### 0 dB Pink Noise (Noise Equal to Voice)

- PK2, PK3 (S, C, V), CO: And so, my fellow Americans, ask not what your country can do for you, ask what you can do for your country.
- S NE: And so my fellow America as not your country can do for you as what you can do for your country
- S MB: And so my governor asked, "Sot, what your country is going to do for you, and what you can do for your country."
- MS: And so, my fellow Americans, as such, what your country can do for you, as what you can do for your country,
- C NE: And so my fellow on there as not what your country can do for you as what you can do for your country. V NE: the same with "what we can do".

### Real Street Ambience (`sava-speech.wav`, 22.9s)

- S PK2 (2t, 4t): Then you take the second exit, and after that, you meant the other one. The other one. Then left.
- S PK3: Then you take the second exit and after that you Wait, I meant the other one. The other one. Then left.
- S NE: Then you take the second exit, and after that you meant the other one, the other one then left
- S MB: Then you take the second exit and after that you have the other one the other one then left
- C/V PK2: Then you take the second exit, and after that, wait, I meant the other one. The other one, then left.
- C/V PK3: Then you take the second exit, and after that you wait, I meant the other one. The other one. Then left.
- CO: Then you take the second exit, and after that, you wait. I meant the other one. The other one, then left.
- MS: Then you take the second exit, and after that you... Wait, I meant the other one. The other one. Then left.
- C/V NE: Then you take the second exit, and after that you I meant the other one, the other one then left

### Tech Product Names (`product-names.wav`, first 180 chars)

- S PK2 (2t, 4t), C/V PK3, CO: Welcome to Quirk Quid Quill Inc., where finance meets innovation. Explore diverse offerings from the P3 Quattro, a unique investment portfolio quadrant, to the O3 Omni, a platform …
- S PK3: the same without the comma after "quadrant". C/V PK2: the same with "QuirkQuidQuill".
- MS: Welcome to Quirk Quirk Quill Inc. We're finance meets innovation. Then as S PK3.
- S NE: Welcome to Quark Quid Inc.  where Finance Meets Innovation Explore diverse offerings from the P three quatro a unique investment portfolio quadrant to the O Three Omni, a platform …
- C/V NE: Welcome to Quirk Quid Inc, where finance meets innovation explore diverse offerings from the P three quatro a unique investment portfolio quadrant to the O three Omni, a platform f…
- S MB: Welcome to Cork Quid Quill Inc., where finance meets innovation, delve into unconventional bond markets with our B3 Bond X and our and experience non-standard equity trading with E…

## 8. Architecture, Configuration & Reproduction

### Local Runtimes

Catalog: `paseo/packages/server/src/server/speech/providers/local/sherpa/model-catalog.ts`.

- **`sherpa-onnx` v2.0.4** (`sherpa-onnx-node`, `native/sherpa/sherpa_shim.cc` for Porffor): ONNX Runtime CPU for `.tar.bz2` archives: offline transducers (Parakeet v2/v3/Small, GigaAM), online streaming (Nemotron 3.5), Moonshine v2, Whisper, SenseVoice, Dolphin, and TTS (Kokoro, Kitten, Piper).
- **`transcribe.cpp` v0.6.0** (`transcribe-cpp` N-API): GGML for single-file `.gguf` models (`gguf-*`) on Vulkan, Metal, CUDA or CPU.

### Configuration & Settings

- **Device:** `features.{dictation,voiceMode}.stt.device` (`"auto"` default, `"gpu"`, `"cpu"`), overridden by `PASEO_{DICTATION,VOICE}_LOCAL_STT_DEVICE`.
- **Model:** `features.{dictation,voiceMode}.stt.model`, overridden by `PASEO_{DICTATION,VOICE}_LOCAL_STT_MODEL`.
- **Settings → Voice** in TPUI (`native/tpui/src/ui/voice_settings.rs`) and the Paseo app (`paseo/packages/app/src/screens/settings/voice/speech-provider-sheet.tsx`): engine filter (`All`/`sherpa-onnx`/`transcribe.cpp`), device (`Auto`/`GPU`/`CPU`) and one-click **Recommended setups** matching the summary above.

### Reproducing the Benchmark Lab

```sh
bun scripts/stt-benchmark-lab.ts
```

It downloads `transcribe.cpp` v0.6.0 audio samples into `~/.cache/turbopaseo/stt-samples` (SHA-256 verified), generates stress clips via `ffmpeg`, downloads missing models to `~/.paseo/models/local-speech`, runs isolated Node workers (`scripts/stt-bench-worker.mjs`; `transcribe-cpp` N-API finalizers require Node >= 22) and writes `/tmp/stt-bench-lab/results.json`.
