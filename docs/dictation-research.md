# Dictation research

Written 2026-12-29. What is worth testing next is in the [dictation roadmap](dictation-roadmap.md).

Each figure has one of four sources:

- "Code": the desktop app at `b756f50` and its pinned Paseo, `f5703a450`.
- "Benchmark": the [transcription benchmark](transcription-benchmark.md), December 2026.
- "Measured": August 2026 on the benchmark's host (Ryzen 9 9950X), on the CPU with `sherpa-onnx`
  1.13. The scripts and raw output are not in this repository, so repeat a figure before a default
  depends on it.
- "Published": the linked source, not checked here.

## Settings

| Setting | Use | Source |
| --- | --- | --- |
| English, whole phrase | Parakeet v2, on the GPU if there is one | Benchmark: 0% errors, 45 ms for 11 s of speech on the GPU, 763 to 966 ms on the CPU |
| Mandarin, or Mandarin mixed with English, on the CPU | SenseVoice Small int8 | Measured: 97.3% of characters right on 20 s of a Mandarin talk, 0.017 s of computing per second of speech. Mixed speech was tested on one synthetic sentence |
| Mandarin on the GPU | Cohere Transcribe 2.0 Nano | Benchmark. Not compared with SenseVoice |
| Decoding | Greedy | Measured: beam search with hints changed accuracy by at most 0.01 on general speech |
| Number formatting in SenseVoice | On, as today | Measured: writes `6502` and `12%` |
| Threads for a streaming model | 2 | Measured: chosen over 4 in a grid of steps and threads |
| Threads for a whole phrase | Open | Benchmark: 4 threads beat 2 on 11 s of speech and lost on 3.6 s, 35 s and 56 s |
| Audio per step of a streaming model | 160 ms | Measured: 320 ms gave the same first text and accuracy for 12% less computing |
| GPU for a small streaming model | No | Measured: 26 ms of computing per 160 ms of audio on the CPU, so the wait is for audio |
| When to transcribe | At a pause | Measured: a 2 s phrase took 41 ms, an 18 s one 683 ms (different models and languages) |

The pinned Paseo runs local models with `sherpa-onnx` on the CPU only. The GPU rows need
`transcribe.cpp` support in it first.

## Where the time goes today

From the code:

| Step | Today |
| --- | --- |
| Capture | The desktop app sends 160 ms at a time. The browser app captures 4,096 samples at a time, 85 ms at 48 kHz |
| Transcription | Local models start at the end of the dictation, or after every 15 s of audio. The cut at 15 s ignores words and pauses |
| Text while speaking | None from local models before the first 15 s |
| End of speech, hands-free | 1.45 s of silence |
| End of turn, voice mode | Silero with a threshold of 0.5, 800 ms to confirm speech and 1 s of silence |
| Model loading | At the first dictation. The speech worker stops after 5 idle minutes, so the next one loads it again |
| Decoding | Greedy, 2 threads |
| Hints | None. Local models ignore the transcription prompt |

Hands-free, the wait for silence is longer than the transcription. After 11 s of English it is 1,450
ms of silence and then 45 ms on the GPU or 966 ms on the CPU with 2 threads. A faster model can save
at most 3% of that wait on the GPU and 40% on the CPU, before network time.

Loading took 2.3 s for Parakeet v2 in `sherpa-onnx` and 288 ms in `transcribe.cpp` on the GPU
(benchmark). It runs while the user speaks, so it delays only dictations shorter than that.

## Text while speaking

Measured on 20 s of a recorded English talk, 2 threads, 160 ms steps. "First text" and "usable text"
(without single stray words) are how much speech the model needed, without computing time. Accuracy
is one minus the word error rate against automatic captions of about 55 words, so compare rows and
ignore the absolute level.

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

- For English, running Parakeet again on a growing clip gave text earlier and with fewer errors than
  either streaming model. Every run decodes the clip from its start, so the cost grows with its
  length. At the benchmark's 45 ms for 11 s, a run every 320 ms would keep the GPU busy 14% of the
  time (calculated, not measured).
- Waiting for audio sets the delay of a streaming model. X-ASR wrote its first word after 640 ms of
  speech, but needed only 26 ms of computing per 160 ms step (median over a 61-minute talk, p95 29
  ms).
- Text shown while speaking can be replaced at each pause by a whole-phrase model: Parakeet for
  English, SenseVoice as soon as the text has a Chinese character. The better text took 41 ms after
  a 2 s Mandarin phrase and 683 ms after 18 s of English.
- Only the corrected text should go to an agent. Partial text can hold words nobody said.
- X-ASR kept its accuracy up to 1.5 times normal speed with the pitch unchanged, and fell to 0.455
  at 2 times.

Parakeet Unified EN 0.6B can do both jobs with one set of weights, and `transcribe.cpp` v0.6.0 runs
it. Published word error rates on 512 LibriSpeech clips, by how much audio it waits for: 5.76% at 80
ms, 1.90% at 160 ms, 1.64% at 320 ms and 1.40% at 1.12 s ([model
sheet](https://github.com/handy-computer/transcribe.cpp/blob/v0.6.0/docs/models/parakeet-unified-en-0.6b.md)).
It has not been run here.

## Numbers, names and hints

Measured on one real talk and on synthetic speech:

| Spoken | Parakeet v3 | SenseVoice | X-ASR |
| --- | --- | --- | --- |
| "sixty-five oh two" (real talk) | `6502` | `65 or2` | `sixty five or two` |
| "Q3 ARR missed the SLA by 12.4%" | `Q3 ARR missed the SLA by 12.4%` | `Q free AR`, `the F` | `Q three A R`, `S L A`, `twelve point four` |
| 型号是六五零二 | English words | `型号是6502。` | `二十六五零` |
| Q3 ARR 同比增长百分之十二 | almost nothing | `Q3同比增长12%。`, without ARR | `Q I Banch` |

X-ASR has no digits in its vocabulary. In the benchmark Nemotron 3.5 has the same habit and writes
"P three quatro" for "P3 Quattro".

A rule pass over the text turns number words into digits, joins spelled letters and replaces known
mishearings. On X-ASR's output it raised the required terms found from none to all in the real talk,
and from none to 3 of 4 in the Q3 sentence. It could not help with two synthetic clips that the
model had misheard. It took 0.04 ms. The rules must never change one amount into another.

Hints for X-ASR through `sherpa-onnx` (`modified_beam_search`, 4 paths, score 1.5) found the fourth
term, ARR. They did not move the first text and cost 1 ms per step. Most of the test hints were
skipped because they had digits or pieces missing from the model's vocabulary. `sherpa-onnx` takes
hints only for [transducer models](https://k2-fsa.github.io/sherpa/onnx/hotwords/index.html), so not
for SenseVoice or Whisper. In `transcribe.cpp`, Whisper, Qwen3-ASR and Fun-ASR-Nano take a word
list, and the model sheets of Parakeet name none.

No model wrote an invented product name correctly from synthetic speech.

## Predicting the next words

A table of word sequences can guess the next two to five syllables, shown faintly after the text and
never sent. A guess counts as right when its first syllable (English) or character (Chinese) is
right. English words are asked three times: before the word, after its first letter and after its
second.

Measured on 47 recordings in English and Mandarin. The parameters were tuned on 12 talks only. The
last column is 13 unedited online meetings with 159,055 guesses. The reference is X-ASR's text,
without human correction.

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

- Learning from the session added the most for almost no time. 37% of English words had already been
  said within the last 50 words, and 75% within the last 1,000.
- A language model that writes the continuation itself was right 7% to 9% of the time. It helps only
  when it chooses among the table's guesses.
- The length of the prompt mattered more than the size of the model. With Qwen3-1.7B-Base, going
  from 5 to 128 words of context raised the gain from 179 to 412 right guesses on the same sample.
  The 4B model reached 441 for 39 ms a guess.
- Base models beat their instruction-tuned versions.
- 1,000 variations of the table's parameters gained 0.06 points.
- The language model must not push down a word the user corrected, or push up an unknown word heard
  fewer than three times. The score does not show these errors, so they need tests.
- A late answer should cost one guess. A first version switched the language model off for 20 s
  after each timeout, and in one short test lost 93% of the calls to a healthy server.
- Without a limit on what a session learns, a guess took 10 ms in a long talk instead of 0.2 ms.

Even with the language model almost two of three first guesses are wrong, so a guess must be easy to
ignore. After two letters more than half are right, which suits typing better than speech. The letters
were taken from transcripts of speech, so real typing is untested.

## Measuring it

- Take the start of speech from the sound level. Caption times are off by a varying amount.
- Record the first right word as well as the first text. In the English runs Whisper Tiny had the
  earliest text, often words that were not said.
- Feed audio at speaking pace. The benchmark's "Stream TTFT" feeds 160 ms steps as fast as the model
  takes them, so its 372 ms for Nemotron is computing time and leaves out the wait for audio.
- The benchmark has no such figure for any `transcribe.cpp` model. Its script ignores errors while
  streaming, so streaming with `transcribe.cpp` is unproven here.
- Score numbers and names separately. By word errors, `65.02` can beat `6502`.
- The benchmark's speed, noise and distortion tests all use one 11 s clip of 22 words. One wrong
  word is 4.5%, and the best models make no error, so these tests cannot rank them.
- After switching a part off, check that it made no calls. One comparison here ran with the language
  model still on and showed no difference.
