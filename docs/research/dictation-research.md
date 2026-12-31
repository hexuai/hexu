# Dictation research

Written 2026-12-29. Next steps: [dictation roadmap](dictation-roadmap.md). Sources: **Code** = TPUI `b756f50` + Paseo `f5703a450`; **Benchmark** = [transcription benchmark](transcription-benchmark.md) (Dec 2026); **Measured** = Aug 2026, Ryzen 9 9950X CPU, `sherpa-onnx` 1.13 (no scripts/raw data in repo; re-verify before defaults); **Published** = linked source (unverified).

[All documentation](../README.md) · [Voice settings](../guides/tpui.md#budgets-and-voice) · [Latency](#where-the-time-goes-today) · [Live text](#text-while-speaking) · [Evaluation](#measuring-it)

## Settings

- **EN whole phrase:** Parakeet v2, GPU if available (Benchmark: 0% WER; 11 s in 45 ms GPU / 763-966 ms CPU).
- **ZH / mixed (CPU):** SenseVoice Small int8 (Measured: 97.3% char acc on 20 s ZH talk, 0.017 s compute/s; mixed: 1 synthetic clip).
- **ZH (GPU):** Cohere Transcribe 2.0 Nano (Benchmark; uncompared vs SenseVoice).
- **Decoding / SenseVoice ITN:** Greedy (beam+hints <=0.01 general-speech diff); number formatting on (`6502`, `12%`).
- **Threads / step:** Streaming 2t (beat 4t), 160 ms step (320 ms matched first text and acc at -12% compute); whole-phrase threads open (4t beat 2t @ 11 s, lost @ 3.6/35/56 s); CPU for small streaming (26 ms/160 ms audio; audio-bound); transcribe at pauses (different models/langs; see [Text while speaking](#text-while-speaking)).

Pinned Paseo uses `sherpa-onnx` CPU only; GPU needs `transcribe.cpp`.

## Where the time goes today

Code: capture 80 ms (desktop) / 4,096 samples = 85 ms @ 48 kHz (browser); local models rerun on the growing clip (≥240 ms of new audio, at most a third of the time) and at pauses, and cut every 15 s (mid-word); hands-free end-of-speech 1.45 s silence; voice mode Silero (0.5 thresh, 800 ms speech confirm, 1 s silence); loads on 1st dictation & after 5 min idle worker exit; greedy, 2t; local models ignore hints.

Hands-free, silence dominates: after 11 s EN, 1,450 ms silence precedes 45 ms GPU (<=3% savings) or 966 ms 2t CPU (<=40%) before network. Parakeet v2 load: 2.3 s (`sherpa-onnx`) vs 288 ms (`transcribe.cpp` GPU), overlapped with speech (delays short dictations only).

## Text while speaking

20 s EN talk (2t, 160 ms steps; first/usable = audio needed excl. compute; acc = 1-WER vs ~55-word auto-captions, relative):
- Parakeet v3 int8 (growing rerun): first/usable `320/320 ms`, acc `0.855`, `0.041 s/s`, `1,202 MB`
- X-ASR zh-en (160 ms stream): `640/960 ms`, `0.727`, `0.237 s/s`, `687 MB`
- Whisper Tiny (growing): `160/160 ms` (often wrong), `0.691`, `0.058 s/s`, `177 MB`
- Zipformer small zh-en (2023, stream): `800/1,760 ms`, `0.436`, `0.036 s/s`, `163 MB`

20 s ZH talk (char acc; first / acc / compute/s): SenseVoice Small int8 growing (`stray fragment` / 0.973 / 0.017 s), X-ASR (`700 ms` / 0.920 / 0.222 s), Zipformer (`380 ms` / 0.173 / 0.035 s), Whisper Tiny (`English` / 0 / 0.058 s), Parakeet v3 (`none`).

For EN, growing-clip Parakeet beat both streamers on latency/accuracy (cost scales with length; at 45 ms/11 s, 320 ms reruns ≈ 14% GPU). Streaming is audio-bound: X-ASR took 26 ms/160 ms step (61-min med, p95 29 ms), held acc to 1.5× speed (same pitch), fell to 0.455 @ 2×. Pause replacement (Parakeet EN, SenseVoice on Chinese char) took 41 ms (2 s ZH) / 683 ms (18 s EN); send corrected text only. Parakeet Unified EN 0.6B (`transcribe.cpp` v0.6.0, unverified): published LibriSpeech 512-clip WER 5.76% @ 80 ms, 1.90% @ 160 ms, 1.64% @ 320 ms, 1.40% @ 1.12 s ([sheet](https://github.com/handy-computer/transcribe.cpp/blob/v0.6.0/docs/models/parakeet-unified-en-0.6b.md)).

## Numbers, names and hints

Real + synthetic (`Parakeet v3` / `SenseVoice` / `X-ASR`): "sixty-five oh two" → `6502` / `65 or2` / `sixty five or two`; "Q3 ARR missed the SLA by 12.4%" → exact / `Q free AR`, `the F` / `Q three A R`, `S L A`, `twelve point four`; `型号是六五零二` → EN words / `型号是6502。` / `二十六五零`; `Q3 ARR 同比增长百分之十二` → almost nothing / `Q3同比增长12%。` (no ARR) / `Q I Banch`. X-ASR lacks digits (like Nemotron 3.5 `"P three quatro"`). A 0.04 ms rule pass (numbers→digits, acronyms, mishearings) lifted X-ASR required terms 0→all (real talk) and 3/4 (Q3; failed 2 misheard clips; must never alter amounts).

`sherpa-onnx` X-ASR hints (`modified_beam_search`, 4 paths, score 1.5) recovered `ARR` (+1 ms/step, same first text; most hints skipped for missing digits/pieces). Hints work on [sherpa transducers](https://k2-fsa.github.io/sherpa/onnx/hotwords/index.html) only (not SenseVoice/Whisper) and `transcribe.cpp` Whisper/Qwen3-ASR/Fun-ASR-Nano (Parakeet sheets list none). No model nailed an invented synthetic product name.

## Predicting the next words

N-gram guesses next 2-5 syllables (faint UI, never sent; hit = 1st EN syllable / ZH char; EN queried at 0/1/2 letters). 47 EN/ZH clips (12 tuning talks; 13 meetings = 159,055 guesses; ref = raw X-ASR): table `24.96%` talks (0.05 ms) → +session learning `29.75%` → +X-ASR predictor (weak ZH) `30.58%` talks / `30.99%` meetings (0.1 ms) → +LM rerank top 8 EN `36.11%` / `35.73%` (16 ms GPU). Meetings by position (no LM → LM): 0 letters `24.3→24.9%`, 1 `34.5→46.0%`, 2 `45.9→54.3%`.

Session learning gave the largest free gain (37% EN words in prior 50, 75% in prior 1K; must cap or latency hits 0.2→10 ms); free-gen LM hit 7-9%; context > size (Qwen3-1.7B-Base 5→128 words +179→412 hits, 4B 441 @ 39 ms); base > instruct; 1K table sweeps gained 0.06 pts; LM must not demote user corrections or promote <3-seen unknowns (needs tests); timeouts must drop 1 guess only (20 s cooldown lost 93% of calls). ~2/3 initial misses → keep unobtrusive; >50% @ 2 letters fits typing (real typing untested).

## Measuring it

Derive speech start from audio level (captions drift); log first right word alongside first text (Whisper Tiny hallucinates early); feed real-time pace (`stt-benchmark-lab.ts` "Stream TTFT" feeds 160 ms ASAP, so Nemotron's 372 ms omits audio wait; `transcribe.cpp` streaming unmeasured, errors ignored); score numbers/names separately (`65.02` vs `6502`); speed/noise/distortion tests use one 11 s / 22-word clip (4.5%/word), which cannot rank 0%-WER models; verify disabled modules make 0 calls (one test accidentally left LM on).
