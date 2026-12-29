# Dictation research

Written 2026-12-29. Next tests are in the [dictation roadmap](dictation-roadmap.md).

Sources:

- "Code": the desktop app at `b756f50` and its pinned Paseo, `f5703a450`.
- "Benchmark": the [transcription benchmark](transcription-benchmark.md), December 2026.
- "Measured": August 2026 on the benchmark's host (Ryzen 9 9950X), CPU, `sherpa-onnx`
  1.13. Scripts and raw output are not in this repository, so repeat a figure before a default
  depends on it.
- "Published": the linked source, not checked here.

## Settings

| Setting | Use | Source |
| --- | --- | --- |
| English, whole phrase | Parakeet v2, on the GPU if there is one | Benchmark: 0% errors; 11 s of speech in 45 ms on the GPU, 763 to 966 ms on the CPU |
| Mandarin, or mixed with English, on the CPU | SenseVoice Small int8 | Measured: 97.3% of characters right on 20 s of a Mandarin talk, 0.017 s of computing per second of speech. Mixed speech: one synthetic sentence |
| Mandarin on the GPU | Cohere Transcribe 2.0 Nano | Benchmark. Not compared with SenseVoice |
| Decoding | Greedy | Measured: beam search with hints changed accuracy by at most 0.01 on general speech |
| Number formatting in SenseVoice | On, as today | Measured: writes `6502` and `12%` |
| Threads, streaming model | 2 | Measured: chosen over 4 in a grid of steps and threads |
| Threads, whole phrase | Open | Benchmark: 4 beat 2 on 11 s of speech and lost on 3.6 s, 35 s and 56 s |
| Audio per step, streaming model | 160 ms | Measured: 320 ms gave the same first text and accuracy for 12% less computing |
| GPU for a small streaming model | No | Measured: 26 ms of computing per 160 ms of audio on the CPU, so the wait is for audio |
| When to transcribe | At a pause | Measured: a 2 s phrase took 41 ms, an 18 s one 683 ms (different models and languages) |

The pinned Paseo runs local models only with `sherpa-onnx` on the CPU; the GPU rows need
`transcribe.cpp` support first.

## Where the time goes today

From the code:

| Step | Today |
| --- | --- |
| Capture | Desktop: 160 ms at a time. Browser: 4,096 samples, 85 ms at 48 kHz |
| Transcription | Local models start at the end of the dictation or every 15 s of audio, cutting regardless of words and pauses |
| Text while speaking | None from local models before 15 s |
| End of speech, hands-free | 1.45 s of silence |
| End of turn, voice mode | Silero, threshold 0.5, 800 ms to confirm speech, 1 s of silence |
| Model loading | At the first dictation, and again after the speech worker stops at 5 idle minutes |
| Decoding | Greedy, 2 threads |
| Hints | None: local models ignore the transcription prompt |

Hands-free, silence outlasts transcription: after 11 s of English, 1,450
ms of silence, then 45 ms on the GPU or 966 ms on the CPU with 2 threads. A faster model saves
at most 3% of that wait on the GPU and 40% on the CPU, before network time.

Loading Parakeet v2 took 2.3 s in `sherpa-onnx` and 288 ms in `transcribe.cpp` on the GPU
(benchmark). It runs while the user speaks, so it delays only shorter dictations.

## Text while speaking

Measured on 20 s of a recorded English talk, 2 threads, 160 ms steps. "First text" and "usable text"
(no single stray words) are the speech the model needed, without computing time. Accuracy
is one minus word error rate against automatic captions of about 55 words: compare rows, not
absolute levels.

| Model | Kind | First text | Usable text | Accuracy | Computing per second | Memory |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Parakeet v3 int8 | Whole phrase, run again on a growing clip | 320 ms | 320 ms | 0.855 | 0.041 s | 1,202 MB |
| X-ASR zh-en, 160 ms | Streaming | 640 ms | 960 ms | 0.727 | 0.237 s | 687 MB |
| Whisper Tiny | Whole phrase, run again on a growing clip | 160 ms | 160 ms, often wrong | 0.691 | 0.058 s | 177 MB |
| Zipformer small zh-en (2023) | Streaming | 800 ms | 1,760 ms | 0.436 | 0.036 s | 163 MB |

The same on 20 s of a Mandarin talk, scored by character:

| Model | First text | Accuracy | Computing per second |
| --- | ---: | ---: | ---: |
| SenseVoice Small int8, growing clip | not known, the figure was a stray fragment | 0.973 | 0.017 s |
| X-ASR zh-en, 160 ms | 700 ms | 0.920 | 0.222 s |
| Zipformer small zh-en (2023) | 380 ms | 0.173 | 0.035 s |
| Whisper Tiny | wrote English | 0 | 0.058 s |
| Parakeet v3 int8 | none | no text | |

- For English, rerunning Parakeet on a growing clip was earlier and more accurate than
  both streaming models. Each run decodes from the start, so cost grows with
  length. At the benchmark's 45 ms for 11 s, a run every 320 ms would use 14% of the GPU
  (calculated).
- Waiting for audio sets a streaming model's delay. X-ASR wrote its first word after 640 ms of
  speech but computed only 26 ms per 160 ms step (median over a 61-minute talk, p95 29
  ms).
- A whole-phrase model can replace early text at each pause: Parakeet for
  English, SenseVoice once the text has a Chinese character. That took 41 ms after
  a 2 s Mandarin phrase and 683 ms after 18 s of English.
- Send only corrected text to an agent: partial text can hold words nobody said.
- X-ASR kept its accuracy up to 1.5 times normal speed at unchanged pitch and fell to 0.455
  at 2 times.

Parakeet Unified EN 0.6B can do both jobs, and `transcribe.cpp` v0.6.0 runs
it. Published word error rates on 512 LibriSpeech clips by audio waited for: 5.76% at 80
ms, 1.90% at 160 ms, 1.64% at 320 ms, 1.40% at 1.12 s ([model
sheet](https://github.com/handy-computer/transcribe.cpp/blob/v0.6.0/docs/models/parakeet-unified-en-0.6b.md)).
Not run here.

## Numbers, names and hints

Measured on one real talk and synthetic speech:

| Spoken | Parakeet v3 | SenseVoice | X-ASR |
| --- | --- | --- | --- |
| "sixty-five oh two" (real talk) | `6502` | `65 or2` | `sixty five or two` |
| "Q3 ARR missed the SLA by 12.4%" | `Q3 ARR missed the SLA by 12.4%` | `Q free AR`, `the F` | `Q three A R`, `S L A`, `twelve point four` |
| 型号是六五零二 | English words | `型号是6502。` | `二十六五零` |
| Q3 ARR 同比增长百分之十二 | almost nothing | `Q3同比增长12%。`, without ARR | `Q I Banch` |

X-ASR has no digits in its vocabulary; Nemotron 3.5 likewise writes
"P three quatro" for "P3 Quattro" (benchmark).

A rule pass turns number words into digits, joins spelled letters and replaces known
mishearings. On X-ASR it raised the required terms found from none to all in the real talk
and to 3 of 4 in the Q3 sentence, in 0.04 ms, but could not help two synthetic clips the
model had misheard. The rules must never change one amount into another.

Hints for X-ASR through `sherpa-onnx` (`modified_beam_search`, 4 paths, score 1.5) found the fourth
term, ARR, for 1 ms per step without moving the first text. Most test hints were
skipped for digits or pieces missing from the vocabulary. `sherpa-onnx` takes
hints only for [transducer models](https://k2-fsa.github.io/sherpa/onnx/hotwords/index.html), not
SenseVoice or Whisper. In `transcribe.cpp`, Whisper, Qwen3-ASR and Fun-ASR-Nano take a word
list; Parakeet's model sheets name none.

No model wrote an invented product name correctly from synthetic speech.

## Predicting the next words

A table of word sequences can guess the next two to five syllables, shown faintly after the text and
never sent. A guess is right when its first syllable (English) or character (Chinese) is.
English words are asked three times: before the word and after its first and second letters.

Measured on 47 recordings in English and Mandarin, with parameters tuned on 12 talks. "Meetings"
are 13 unedited online meetings with 159,055 guesses. The reference is X-ASR's text,
uncorrected.

| Method | Tuning talks | Meetings | Time per guess |
| --- | ---: | ---: | ---: |
| Word table | 24.96% | not measured | 0.05 ms |
| And words learned in the session | 29.75% | not measured | about the same |
| And X-ASR's predictor network where the Chinese table is weak | 30.58% | 30.99% | 0.1 ms |
| And a language model that reorders the table's 8 best English guesses | 36.11% | 35.73% | 16 ms on the GPU |

On the meetings, by position:

| Position | Without the language model | With it |
| --- | ---: | ---: |
| Before the word | 24.3% | 24.9% |
| After one letter | 34.5% | 46.0% |
| After two letters | 45.9% | 54.3% |

- Learning from the session added the most for almost no time: 37% of English words had been
  said within the last 50 words, 75% within the last 1,000.
- A language model writing the continuation itself was right 7% to 9% of the time. It helps only
  by choosing among the table's guesses.
- Prompt length mattered more than model size. With Qwen3-1.7B-Base, going
  from 5 to 128 words of context raised the gain from 179 to 412 right guesses on one sample;
  the 4B model reached 441 at 39 ms a guess.
- Base models beat their instruction-tuned versions.
- 1,000 variations of the table's parameters gained 0.06 points.
- The language model must not push down a word the user corrected, or push up an unknown word heard
  fewer than three times. The score does not show this, so it needs tests.
- A late answer should cost one guess. A first version switched the language model off for 20 s
  per timeout and in one short test lost 93% of the calls to a healthy server.
- Without a limit on session learning, a guess took 10 ms in a long talk instead of 0.2 ms.

Even with the language model almost two of three first guesses are wrong, so they must be easy to
ignore. After two letters more than half are right, which suits typing better than speech. The letters
came from transcripts, so real typing is untested.

## Measuring it

- Take the start of speech from the sound level; caption times are off by varying amounts.
- Record the first right word as well as the first text: Whisper Tiny's English text was
  earliest, often with words not said.
- Feed audio at speaking pace. The benchmark's "Stream TTFT" feeds 160 ms steps as fast as the model
  takes them, so Nemotron's 372 ms is computing time without the wait for audio.
- The benchmark has no such figure for `transcribe.cpp`, and its script ignores streaming
  errors, so streaming there is unproven.
- Score numbers and names separately. By word errors, `65.02` can beat `6502`.
- The benchmark's speed, noise and distortion tests use one 11 s clip of 22 words. One wrong
  word is 4.5% and the best models make none, so they cannot rank them.
- After switching a part off, check that it made no calls. One comparison here ran with the language
  model still on and showed no difference.
