# Transcription Benchmark Lab: `sherpa-onnx` v2.0.4 vs `transcribe.cpp` v0.6.0

## Executive Summary & Recommendations

Warm 11 s latency unless noted (`RT` = × real time):
- **Best overall (GPU: Vulkan/Metal/CUDA):** `transcribe.cpp` + `gguf-cohere-transcribe-2.0-nano-q8`: 0.0% WER all stress tests, **49 ms** (225× RT), 230 ms / 56 s, **405 MB** RSS, word timestamps, 14 auto-detected languages incl. CJK (beat Nemotron on JA/ZH).
- **Fastest EN-only (GPU):** `transcribe.cpp` + `gguf-parakeet-tdt-0.6b-v2-q8`: 0.0% WER, **45 ms** (245× RT), 83 ms / 35.3 s, lowest RSS (**346 MB**).
- **Best EN-only (CPU):** `sherpa-onnx` + `parakeet-tdt-0.6b-v2-int8`: 0.0% WER, **763-966 ms** (11-14× RT), ~2.5-3× faster than `transcribe.cpp` CPU, slower load (2.3-3.0 s vs 588 ms).
- **Fastest lightweight CPU / cold-start:** `transcribe.cpp` + `gguf-moonshine-streaming-medium-q8`: **31 ms** mmap load, 614 ms CPU (17.9× RT), 92 ms Vulkan (119× RT), 296 MB download; weaker in noise.
- **Best European multilingual (CPU):** `sherpa-onnx` + `parakeet-tdt-0.6b-v3-int8`: **602 ms** (18.3× RT), 25 European languages (no CJK), near-0% WER.
- **Streaming multilingual (40 locales):** `transcribe.cpp` + `gguf-nemotron-3.5-asr-streaming-0.6b-q8`: 5.5× faster CPU than `sherpa-onnx` (810 vs 4,418 ms), 28× RT Vulkan; weaker in noise, no numeric ITN (`"P three quatro"`).

**Key findings:** (1) On RX 7900 XTX Vulkan, `transcribe.cpp` is **15-21× faster** than `sherpa-onnx` CPU on Parakeet v2 (**4.7× less RSS**, **8× faster load**). (2) Offline Parakeet v2 & Cohere held **0.0% WER** down to `-5 dB` pink noise, `2.25×` speed, and 4-way combo; streaming Nemotron/Moonshine degraded past `+5 dB`. (3) 0 hallucinations (`""`) across all 16 configs on 8 s silence & 15 s noise. (4) `sherpa-onnx-node@2.0.4` throws `Got invalid dimensions for input: in_n_layer_self_k_cache for index 4: Got 0 Expected 128` on `sherpa-onnx-cohere-transcribe-2.0-nano-int8` (`""` / 100% WER, marked broken below); use `gguf-cohere-transcribe-2.0-nano-q8`.

## Test Environment & Methodology

Ryzen 9 9950X (16C/32T), Radeon RX 7900 XTX 24 GB (Vulkan 1.4.370 / RADV NAVI31); `sherpa-onnx-node` v2.0.4 (ONNX CPU) vs `transcribe-cpp` v0.6.0 (GGML CPU/Vulkan0); isolated Node subprocesses for cold load & Peak RSS (`VmHWM`); case/punctuation-normalized WER.

Shorthand: **S** = `sherpa-onnx` (4 threads unless marked `2t`, the runtime's default); **C**/**V** = `transcribe.cpp` Q8 CPU/Vulkan; **PK2/PK3** = Parakeet v2/v3; **CO** = Cohere 2.0 Nano; **NE** = Nemotron 3.5 (S: 560 ms steps, 372 ms TTFT); **MS** = Moonshine Streaming Medium; **MB** = Moonshine v2 Base.

## 1. Overall Head-to-Head Summary

`Load ms / RSS MB | WER % Clean / Speed(0.75-2x) / Noise(20-0dB) / Torture` (latency: [section 5](#5-latency-scaling-short-36s---medium-11s---long-353s---tech-561s)):
- S PK2 2t `2339/1629 | 0/0/0/0`; S PK2 4t `2989/1617 | 0/0/0/0`; S PK3 `5442/1645 | 0/0/0/0.9`; S CO (broken) `6529/1312 | 100/100/100/100`; S NE `6055/1223 | 3.5/0/9.1/4.5`; S MB `1744/934 | 1.3/1.8/9.1/6.4`
- C PK2 `588/1495 | 0/0/0/0`; C PK3 `904/1555 | 1.8/0/0/0`; C CO `162/1227 | 0/0/0/0`; C MS `31/1147 | 3.5/0.9/5.7/3.6`; C NE `480/1599 | 3.5/0/10.2/5.5`
- V PK2 `288/346 | 0/0/0/0`; V PK3 `281/356 | 1.8/0/0/0`; V CO `326/405 | 0/0/0/0`; V MS `148/473 | 3.5/0.9/5.7/3.6`; V NE `402/394 | 3.5/0/12.5/2.7`

## 2. Gradual Speed Ramp (WER on JFK 11s, Pitch-Preserving `atempo`)

0.0% at 0.75-2.25× (0.25× steps) except: S NE 13.6% @ 2.25×; S MB 9.1% @ 2.00×, 4.5% @ 2.25×; C/V MS 4.5% @ 1.50×, 18.2% @ 2.25×; C/V NE 9.1% @ 2.25×.

## 3. Pink-Noise SNR Sweep (WER on JFK 11s)

0.0% clean..`-5 dB` for PK2, C/V PK3, CO. Others (`+20/+10/+5/0/-5 dB` %): S PK3 `0/0/0/0/13.6`; S NE `4.5/4.5/9.1/18.2/68.2`; S MB `0/0/0/36.4/36.4`; C/V MS `0/0/9.1/13.6/18.2`; C NE `4.5/9.1/9.1/18.2/45.5`; V NE `4.5/9.1/9.1/27.3/45.5`.

## 4. Acoustic Torture & Hallucination Gate

Bluetooth bandpass, reverb, quiet (-24 dB), clipped (+18 dB), combo (1.4×, +10 dB, reverb, bandpass). 0.0% except: Combo (S PK3 4.5%, S NE 18.2%, S MB 22.7%, C/V MS 18.2%, C NE 27.3%, V NE 13.6%), S NE quiet 4.5%, S MB reverb 4.5% & clipped 4.5%.

## 5. Latency Scaling (Short 3.6s -> Medium 11s -> Long 35.3s -> Tech 56.1s)

ms (`Cold 11s / Warm 3.6 / 11.0 / 35.3 / 56.1s`):
- S: PK2 2t `845/304/966/3501/5751`; PK2 4t `618/423/763/3889/8714`; PK3 `798/643/602/2713/5893`; CO (broken) `8/5/8/64/89`; NE `4055/890/4418/9001/12803`; MB `626/203/776/5268/5751`
- C: PK2 `897/131/2281/1990/8221`; PK3 `1999/249/1621/8096/2983`; CO `1406/236/2611/3056/4187`; MS `704/188/614/3787/4233`; NE `871/230/810/2122/3712`
- V: PK2 `166/33/45/83/264`; PK3 `106/40/120/248/459`; CO `190/27/49/155/230`; MS `244/31/92/475/630`; NE `249/389/392/1703/8085`

## 6. Multilingual Auto-Detection Sample Outputs (No Language Hint)

Latency ms (`DE/ES/FR/JA/ZH`; S CO `""` in 8 ms, FR 9 ms): S PK3 `1237/1539/1151/1730/2995`, S NE `3637/2616/2411/3618/5088`, C PK3 `617/531/482/537/415`, V PK3 `102/122/140/126/126`, C CO `365/443/622/461/439`, V CO `52/58/51/58/49`, C NE `577/504/613/429/444`, V NE `250/237/219/239/197`.

- **DE (`fleurs-de.wav`):** CO, C/V NE: *"Er griff auch alles an, was ins Wasser kam. Selbst ein großer Dinosaurier wie der T-Rex war ihm nicht gewachsen."* PK3: `kam:` (S PK3 `T Rex`); S NE: double space after `kam.`, no `.`.
- **ES (`fleurs-es.wav`):** CO, C/V NE: *"Fue tanta la cantidad de gente que se concentró que no todos pudieron acceder al funeral en la Plaza de San Pedro."* PK3: `plaza`; S NE: no `.`.
- **FR (`fleurs-fr.wav`):** PK3, CO: *"L'accident a eu lieu en terrain montagneux, et il semblerait que cela ait été causé par un incendie malveillant."* S NE: no `.`; C/V NE: no comma.
- **JA (`fleurs-ja.wav`):** CO: `インターネットで敵対的環境コースについて検索すると、おそらく現地企業の住所が出てくるでしょう。`; C/V NE: `敵体的` (S NE drops `、`/`。`); S PK3: `Intannet today tiktaj tik kampjok sen zakon u sorrak Genghiski u nož.`; C/V PK3: `Intannetodektaj tik kankjok sen citi Kensak Suratok u soraki nožiršad show.`
- **ZH (`fleurs-zh.wav`):** CO: `这并不是告别-这是一个篇章的结束-也是新篇章的开始。`; C/V NE: `这并不是告别, 这是一个偏章的结束, 也是新偏章的开始。` (S NE drops `。`); S PK3: `Tobin bus gobierne, pjang djezue y se simple cache.`; C PK3: `Tirbin bus gab, to see the pjunjana jesh, yes pijn jana cache.` (V PK3 starts `Tiring bus goblje`).

## 7. Qualitative Stress Samples

Covers C+V unless split; S CO returned `""` on all 4.

- **JFK ref (Combo & 0 dB):** *"And so, my fellow Americans, ask not what your country can do for you, ask what you can do for your country."*
  - **Combo (1.4×, +10 dB, reverb, bandpass):** S PK2, CO = exact; C/V PK2 `for you. Ask`; C/V PK3 no 1st comma; S PK3 `And so will my fellow Americans. Ask...`; S NE `And Solike Lower ask not... for you ask...` (no punct); S MB `And so will I, fellow nerds. And not... for you, and what...`; MS `And so will I, fellow Americans. And not... for you and what...`; C NE `And so I fell in earth as not... for you as what...` (no commas); V NE `And so my earth ask not... for you as what...` (no commas).
  - **0 dB pink noise:** PK2/PK3 (all), CO = exact; S NE `And so my fellow America as not your country... for you as what...` (no punct); S MB `And so my governor asked, "Sot, what your country is going to do for you, and what you can do for your country."`; MS `...Americans, as such, what... for you, as what... country,`; C NE `And so my fellow on there as not... for you as what...` (no commas; V NE also `what we can do`).
- **Street (`sava-speech.wav`, 22.9 s):** Baseline for diffs (C/V PK2 output, not a reference): *"Then you take the second exit, and after that, wait, I meant the other one. The other one, then left."*
  - S PK2: drops `wait, I`, writes `you meant... one. Then`; S PK3: drops commas before `and` and after `that`, writes `you Wait, I... one. Then`; S NE: drops comma after `that`, `wait, I`, and period (`you meant..., the other one then left`); S MB: drops commas/period (`you have the other one the other one then left`); C/V PK3: drops comma after `that` (`you wait, I... one. Then`); CO: `you wait. I...`; MS: drops comma after `that` (`you... Wait, I... one. Then`); C/V NE: drops comma after `that` (`you I meant..., the other one then left`).
- **Tech names (`product-names.wav`, 180 chars):** S PK2, C/V PK3, CO: *"Welcome to Quirk Quid Quill Inc., where finance meets innovation. Explore diverse offerings from the P3 Quattro, a unique investment portfolio quadrant, to the O3 Omni, a platform …"*
  - S PK3 drops comma after `quadrant`; C/V PK2 `QuirkQuidQuill`; MS `Welcome to Quirk Quirk Quill Inc. We're finance meets innovation.` then as S PK3; S NE `Quark Quid Inc.  where Finance Meets Innovation Explore... P three quatro... O Three Omni...` (no commas before `Omni,`); C/V NE `Quirk Quid Inc, where finance meets innovation explore... P three quatro... O three Omni, a platform f…`; S MB `Welcome to Cork Quid Quill Inc., where finance meets innovation, delve into unconventional bond markets with our B3 Bond X and our and experience non-standard equity trading with E…`.

## 8. Architecture, Configuration & Reproduction

Catalog: `paseo/packages/server/src/server/speech/providers/local/sherpa/model-catalog.ts`.
- **`sherpa-onnx` v2.0.4** (`sherpa-onnx-node`, `native/sherpa/sherpa_shim.cc` on Porffor): ONNX CPU `.tar.bz2` (Parakeet v2/v3/Small, GigaAM, streaming Nemotron 3.5, Moonshine v2, Whisper, SenseVoice, Dolphin; TTS Kokoro/Kitten/Piper).
- **`transcribe.cpp` v0.6.0** (`transcribe-cpp` N-API): GGML `.gguf` (`gguf-*`) on Vulkan, Metal, CUDA, CPU.
- **Config:** `features.{dictation,voiceMode}.stt.device` (`"auto"` default, `"gpu"`, `"cpu"`) and `features.{dictation,voiceMode}.stt.model`, overridden by `PASEO_{DICTATION,VOICE}_LOCAL_STT_{DEVICE,MODEL}`; **Settings → Voice** (`native/tpui/src/ui/voice_settings.rs`, `paseo/packages/app/src/screens/settings/voice/speech-provider-sheet.tsx`) filters engine/device with one-click **Recommended setups**.
- **Reproduce:** `bun scripts/stt-benchmark-lab.ts` (SHA-256 samples → `~/.cache/turbopaseo/stt-samples`, `ffmpeg` clips, models → `~/.paseo/models/local-speech`, isolated Node >=22 `scripts/stt-bench-worker.mjs`, output `/tmp/stt-bench-lab/results.json`).
