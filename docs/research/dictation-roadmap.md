# Dictation roadmap

Written 2026-12-29. Nothing here is built. Figures come from the [dictation
research](dictation-research.md).

Two numbers decide: the time from the last spoken word to the final text, and how many of its words,
numbers and names are right. The time to the first right word comes third, as it
helps only while speaking.

Rules for every experiment:

- Change one thing at a time, on the same recordings, model files and host, in alternating runs.
- Feed audio at speaking pace and report p50 and p95.
- Score words, numbers and names separately, and English and Mandarin separately.
- Record outcomes and rejections in the [research](dictation-research.md).

## Order

| # | Experiment | Why now |
| --- | --- | --- |
| D1 | Recordings and timing | Every other entry needs them |
| D2 | End of speech | Up to 97% of the hands-free wait |
| D3 | Transcribe at pauses | Shortens the final wait on the CPU, and stops cuts inside words |
| D4 | Keep the model loaded | 2.3 s at the first dictation and after 5 idle minutes |
| D5 | Text while speaking | None today before 15 s |
| D6 | Hints and number rules | File names and numbers matter most in prompts |
| D7 | Models for Mandarin and mixed speech | The best two were never compared |
| D8 | Word prediction | 46% right after two letters, 54% with a language model |
| D9 | Smaller settings | Threads, capture, noise |

## D1: recordings and timing

**Question.** How good and fast is dictation on what people say to coding agents?

**Steps.**

- Record prompts with file names, flags, branch names, versions and numbers, in English, Mandarin
  and mixed, with a good and a bad microphone and pauses mid-sentence. Write the
  reference text by hand. Keep recordings of people out of this public repository.
- Extend `scripts/stt-benchmark-lab.ts`: audio at speaking pace, first text, first right word, last
  word to final text, numbers and names found, and streaming errors, now ignored.
- The script replaces all of `transcription-benchmark.md`, including hand-written
  parts such as the summary and section 8. Write the tables to their own file, and save the raw JSON in
  `docs/` instead of `/tmp`.

**Done when** two runs rank the models in the same order without relying on the 11 s
clip.

## D2: end of speech

**Question.** How much of the 1.45 s of silence can go without cutting people off?

**Steps.**

- Start transcribing after 200 ms of silence. Use the result if the silence lasts, drop it if speech
  goes on. The final text is then ready when the wait ends.
- Shorten the wait stepwise to 0.5 s and count sentences cut in two.
- Compare with a model that judges whether the speaker has finished. `transcribe.cpp` v0.6.0 has
  [Smart Turn
  v3.2](https://github.com/handy-computer/transcribe.cpp/blob/v0.6.0/docs/models/smart-turn-v3.2.md)
  (11 MB, published: 93.7% right, about 40 ms on a laptop CPU) and
  [SAVA](https://github.com/handy-computer/transcribe.cpp/blob/v0.6.0/docs/models/sava.md) (28 MB,
  published: 93.4% on the same test, a score every 40 ms).
- Test the 800 ms and 1 s of voice mode the same way.

**Adopt** the shortest wait that cuts no more sentences than 1.45 s does.

## D3: transcribe at pauses

**Hypothesis.** Cutting at pauses instead of every 15 s leaves only the last phrase for
the end.

**Steps.** Commit a phrase after a pause of 200 ms or more. Force a cut, at the quietest point, only when there is none for
15 s or longer. Compare with one pass over the whole recording, as short
phrases give less context.

**Adopt if** the final wait falls and the error rate does not rise.

## D4: keep the model loaded

**Steps.** Load the model when the microphone opens or the message box gets the focus. Try
idle times above 5 minutes. Measure memory: Parakeet v2 takes 1.6 GB in `sherpa-onnx` and 346
MB of host memory in `transcribe.cpp` on the GPU, plus unrecorded GPU memory.

**Adopt if** a 2 s dictation after a break is as fast as the next one.

## D5: text while speaking

**Question.** Which early text is right often enough to be worth reading?

**Steps.** First show that streaming works in `transcribe.cpp`, which the benchmark could not. Compare these, replacing the text at each pause with the whole-phrase result:

1. Parakeet v2 rerun on the current phrase about every 320 ms, on the GPU.
2. Parakeet Unified EN waiting for 160, 320 and 480 ms, which could also write the final text.
3. Nemotron 3.5 at 0, 240, 480 and 1,040 ms.
4. X-ASR zh-en (Apache-2.0, about 610 MB) at 160 ms, for Mandarin and mixed speech.

**Adopt** the most accurate one whose first right word comes within 700 ms at p95 and whose text is
rarely rewritten. The agent gets only the final text. The desktop app must stay within its [frame
budget](../../AGENTS.md#frame-hot-path-and-cache-rules-nativetpui).

## D6: hints and number rules

**Question.** Do words from the workspace make file names, branches and commands come out right?

**Steps.**

- Collect names from the open workspace: files, branches, agents, commands, recent messages. They
  stay on the daemon's host.
- Try hints in `sherpa-onnx` with Parakeet, which needs `modified_beam_search`. Check first that it
  accepts Parakeet's vocabulary, and count skipped hints.
- Try the word lists of Qwen3-ASR and Fun-ASR-Nano in `transcribe.cpp`. Qwen3-ASR 0.6B's sheet
  warns that it repeats the list in its output more often than the 1.7B model.
- Try rules after transcription: number words to digits, spelled letters to acronyms, near matches
  to workspace names. Nemotron and X-ASR need the number rules, Parakeet mostly does not.

**Adopt if** more names are right and no recording gains a wrong number or a name nobody said.

## D7: models for Mandarin and mixed speech

**Steps.** Compare SenseVoice Small, Cohere Transcribe 2.0 Nano, Qwen3-ASR 0.6B and Fun-ASR-Nano on
the Mandarin and mixed recordings. Then test switching: SenseVoice once the text has a
Chinese character, else Parakeet. SenseVoice takes at most 30 s per call in `transcribe.cpp`,
so D3 has to cut before that. Check the non-standard licences of SenseVoice and Fun-ASR-Nano.

**Adopt** a switch only if it beats the best single model.

## D8: word prediction

**Question.** Does predicting words save typing, or hide the delay while speaking?

**Steps.**

1. Build the word table with session learning, without a language model. Learn from the
   user's messages and the agent's replies, with a limit on what is kept.
2. Test it in the message box after one and two typed letters. Count keystrokes saved and
   guesses accepted.
3. Then show it faintly after the text of D5. It is never sent and disappears when the next
   word differs.
4. For Mandarin, add X-ASR's predictor network where the table is weak, if D5 brings that model in.
5. If step 2 is worth keeping, let a small local base model reorder the guesses with 128
   words of context, outside the UI thread, dropping late answers.

Also try starting a session with the words of earlier ones in the project. An earlier attempt
was unusable: its control run did not match the baseline.

**Adopt if** it saves keystrokes in real use and people leave it on. A higher hit rate alone is not
enough.

## D9: smaller settings

- Threads: 1, 2, 4 and 8 on an idle machine, for clips of 2 to 60 s. The benchmark's figures
  conflict, probably because the host was busy.
- Browser capture: `AudioWorklet` with 20 ms steps instead of `ScriptProcessor` with 85
  ms. Like sending 40 instead of 160 ms from the desktop app, it matters only with D5.
- Noise reduction and echo cancelling before the model. Both can remove speech, and Parakeet v2 made
  no error at -5 dB noise without them.
- Int8 against Q8 and Q4 files, for memory and load time.

## Not planned

- Whisper for text while speaking: its first words are often wrong.
- The GPU for small streaming models: the wait is for audio.
- A language model that writes the continuation: 7% to 9% right.
- More tuning of the word table: 0.06 points from 1,000 tries.
- Cloud streaming services: the audio would leave the machine.
