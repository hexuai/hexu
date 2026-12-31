# Dictation roadmap

Written 2026-12-29; unbuilt. Data: [dictation research](dictation-research.md).

Primary metrics: (1) last-word-to-final latency, (2) word/number/name accuracy, (3) time to first right word. Rules: vary 1 parameter on identical clips/models/host in alternating runs; real-time pacing; report p50/p95; score words, numbers, names, EN, ZH separately; log outcomes/rejections in [research](dictation-research.md).

[All documentation](../README.md) · [Voice settings](../guides/tpui.md#budgets-and-voice) · [Transcription benchmark](transcription-benchmark.md)

## Order

Run the experiments in this order.

- [D1 Recordings & timing](#d1-recordings-and-timing) (blocks all)
- [D2 End of speech](#d2-end-of-speech) (<=97% hands-free wait)
- [D3 Pause transcription](#d3-transcribe-at-pauses) (cuts CPU tail, avoids mid-word splits)
- [D4 Keep loaded](#d4-keep-the-model-loaded) (saves 2.3 s cold/5-min load)
- [D5 Live text](#d5-text-while-speaking) (growing-clip reruns are built in)
- [D6 Hints & number rules](#d6-hints-and-number-rules)
- [D7 ZH/mixed models](#d7-models-for-mandarin-and-mixed-speech) (uncompared top 2)
- [D8 Word prediction](#d8-word-prediction) (46→54% @ 2 letters)
- [D9 Smaller settings](#d9-smaller-settings).

## D1: recordings and timing

Record coding prompts (paths, flags, branches, versions, numbers) in EN/ZH/mixed across good/bad mics with mid-sentence pauses; hand-transcribe; keep recordings out of public repo. Extend `scripts/stt-benchmark-lab.ts`: real-time pacing, first text, first right word, last-word-to-final latency, number/name recall, streaming errors (currently ignored). The script overwrites `transcription-benchmark.md`, incl. hand-written parts (summary, §8): write tables to a separate file and store raw JSON in `docs/` (not `/tmp`). **Done:** two runs match rankings without the 11 s clip.

## D2: end of speech

Speculatively transcribe after 200 ms silence (keep if silence holds, drop on resume); step wait 1.45→0.5 s counting split sentences. Compare `transcribe.cpp` v0.6.0 turn detectors: [Smart Turn v3.2](https://github.com/handy-computer/transcribe.cpp/blob/v0.6.0/docs/models/smart-turn-v3.2.md) (11 MB, published 93.7%, ~40 ms CPU) & [SAVA](https://github.com/handy-computer/transcribe.cpp/blob/v0.6.0/docs/models/sava.md) (28 MB, 93.4%, score/40 ms). Test voice mode's 800 ms / 1 s similarly. **Adopt:** shortest wait with <= split sentences vs 1.45 s.

## D3: transcribe at pauses

Commit after >=200 ms pause; force quietest-point cut only >=15 s without pause; compare vs full clip (shorter context). **Adopt if** final wait drops without higher WER.

## D4: keep the model loaded

Preload on mic open or composer focus; test >5 min idle timeouts; measure RAM + VRAM (Parakeet v2: 1.6 GB `sherpa-onnx`, 346 MB host `transcribe.cpp` GPU + unrecorded VRAM). **Adopt if** post-break 2 s dictation matches warm speed.

## D5: text while speaking

Dictation reruns the installed model on the growing clip ([measurements](../performance/performance.md#spoken-manager-commands)). Next, prove `transcribe.cpp` streaming works and compare it with this and pause-time whole-phrase replacement: (1) Parakeet v2 GPU rerun / ~320 ms, (2) Parakeet Unified EN @ 160/320/480 ms (may emit final too), (3) Nemotron 3.5 @ 0/240/480/1,040 ms, (4) X-ASR zh-en (Apache-2.0, ~610 MB) @ 160 ms for ZH/mixed. **Adopt** most accurate with p95 first-right-word <=700 ms and low rewrite churn. Agents get final text only; keep TPUI within [frame budget](../../AGENTS.md#frame-hot-path-and-cache-rules-nativetpui).

## D6: hints and number rules

Collect local-only workspace terms (files, branches, agents, commands, recent messages). Test `sherpa-onnx` `modified_beam_search` on Parakeet (check vocab/skips) and `transcribe.cpp` word lists on Qwen3-ASR (0.6B repeats list more than 1.7B) & Fun-ASR-Nano. Test post-rules (numbers→digits, acronyms, fuzzy workspace names; needed by Nemotron/X-ASR, mostly not Parakeet). **Adopt if** names improve with 0 fabricated names or altered numbers.

## D7: models for Mandarin and mixed speech

Compare SenseVoice Small, Cohere 2.0 Nano, Qwen3-ASR 0.6B, Fun-ASR-Nano on ZH/mixed; test switching (SenseVoice once text has a Chinese char, else Parakeet; SenseVoice caps 30 s/call in `transcribe.cpp` → needs D3; check non-standard SenseVoice/Fun-ASR-Nano licenses). **Adopt** switch only if it beats best single model.

## D8: word prediction

(1) Capped word table + session learning (user+agent) without LM; test project-history seeding (prior try invalid: control missed baseline). (2) Measure real keystrokes saved & acceptance in composer @ 1-2 letters. (3) Show faintly after D5 partials (never sent; clears on mismatch); add X-ASR ZH predictor if D5 adds it. (4) If step 2 pays off, add off-UI-thread small local base LM reranker (128-word context, drop late replies). **Adopt if** it saves real keystrokes and users keep it on; hit rate alone is not enough.

## D9: smaller settings

Threads (1/2/4/8) idle on 2-60 s clips (benchmark figures conflict, probably from host load); browser `AudioWorklet` 20 vs `ScriptProcessor` 85 ms & desktop 40 vs 160 ms (D5 only); pre-model noise/echo cancel (can clip speech; Parakeet v2 0% WER @ -5 dB without); Int8 vs Q8 vs Q4 RAM/load.

## Not planned

Whisper streaming (wrong early words); GPU for small streaming (audio-bound); free-gen LM (7-9%); more n-gram tuning (+0.06 pts/1K); cloud streaming (audio leaves host).
