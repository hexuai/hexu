# Dictation roadmap

Written 2026-12-29. Nothing here is built. The figures behind each entry are in [dictation
research](dictation-research.md).

Two numbers decide: the time from the last spoken word to the final text, and how many words,
numbers and names in that text are right. The time to the first right word comes third, because it
helps only while speaking.

Rules for every experiment:

- Change one thing at a time, on the same recordings, model files and host, in alternating runs.
- Feed audio at speaking pace and report p50 and p95.
- Score words, numbers and names separately, and English and Mandarin separately.
- Record the outcome in [dictation research](dictation-research.md), including what was rejected.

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

**Question.** How good and how fast is dictation on what people say to coding agents?

**Steps.**

- Record prompts with file names, flags, branch names, versions and numbers, in English, Mandarin
  and both mixed. Use a good and a bad microphone, and pauses in the middle of a sentence. Write the
  reference text by hand. Keep recordings of people out of the repository, which is public.
- Extend `scripts/stt-benchmark-lab.ts`: audio at speaking pace, first text, first right word, last
  word to final text, and numbers and names found. Report streaming errors, which it now ignores.
- The script replaces all of `transcription-benchmark.md`, including the summary and section 8,
  which were written by hand. Write the tables to a file of their own, and save the raw JSON in
  `docs/` instead of `/tmp`.

**Done when** two runs rank the models in the same order, and that order does not rest on the 11 s
clip.

## D2: end of speech

**Question.** How much of the 1.45 s of silence can go without cutting people off?

**Steps.**

- Start transcribing after 200 ms of silence. Use the result if the silence lasts, drop it if speech
  goes on. The final text is then ready when the wait ends.
- Shorten the fixed wait step by step to 0.5 s and count the sentences cut in two.
- Compare with a model that judges whether the speaker has finished. `transcribe.cpp` v0.6.0 has
  [Smart Turn
  v3.2](https://github.com/handy-computer/transcribe.cpp/blob/v0.6.0/docs/models/smart-turn-v3.2.md)
  (11 MB, published: 93.7% right, about 40 ms on a laptop CPU) and
  [SAVA](https://github.com/handy-computer/transcribe.cpp/blob/v0.6.0/docs/models/sava.md) (28 MB,
  published: 93.4% on the same test, a score every 40 ms).
- Test the 800 ms and 1 s of voice mode the same way.

**Adopt** the shortest wait that cuts no more sentences than 1.45 s does.

## D3: transcribe at pauses

**Hypothesis.** Cutting at pauses instead of every 15 s leaves only the last phrase to transcribe at
the end.

**Steps.** Commit a phrase after a pause of 200 ms or more. Force a cut only when there is none for
15 s or longer, at the quietest point. Compare with one pass over the whole recording, because short
phrases give the model less context.

**Adopt if** the final wait falls and the error rate does not rise.

## D4: keep the model loaded

**Steps.** Load the model when the microphone opens, or when the message box gets the focus. Try
longer idle times than 5 minutes. Measure memory: Parakeet v2 takes 1.6 GB in `sherpa-onnx` and 346
MB of host memory in `transcribe.cpp` on the GPU, plus GPU memory, which the benchmark did not
record.

**Adopt if** a 2 s dictation after a break is as fast as the next one.

## D5: text while speaking

**Question.** Which way of showing text early is right often enough to be worth reading?

**Steps.** Compare these, and replace the text at each pause with the whole-phrase result:

1. Parakeet v2 run again on the current phrase about every 320 ms, on the GPU.
2. Parakeet Unified EN waiting for 160, 320 and 480 ms, which could also write the final text.
3. Nemotron 3.5 at its settings of 0, 240, 480 and 1,040 ms.
4. X-ASR zh-en (Apache-2.0, about 610 MB) at 160 ms, for Mandarin and mixed speech.

First show that streaming works in `transcribe.cpp`, which the benchmark could not.

**Adopt** the most accurate one whose first right word comes within 700 ms at p95 and whose text is
rarely rewritten. The agent gets only the final text. The desktop app must stay within its [frame
budget](../../AGENTS.md#frame-hot-path-and-cache-rules-nativetpui).

## D6: hints and number rules

**Question.** Do words from the workspace make file names, branches and commands come out right?

**Steps.**

- Collect names from the open workspace: files, branches, agents, commands and recent messages. They
  stay on the daemon's host.
- Try hints in `sherpa-onnx` with Parakeet, which needs `modified_beam_search`. Check first that it
  accepts Parakeet's vocabulary, and count the hints it skips.
- Try the word lists of Qwen3-ASR and Fun-ASR-Nano in `transcribe.cpp`. The sheet of Qwen3-ASR 0.6B
  warns that it repeats the list in its output more often than the 1.7B model does.
- Try rules after transcription: number words to digits, spelled letters to acronyms, near matches
  to workspace names. Nemotron and X-ASR need the number rules, Parakeet mostly does not.

**Adopt if** more names are right and no recording gains a wrong number or a name nobody said.

## D7: models for Mandarin and mixed speech

**Steps.** Compare SenseVoice Small, Cohere Transcribe 2.0 Nano, Qwen3-ASR 0.6B and Fun-ASR-Nano on
the Mandarin and mixed recordings. Then test switching by language: SenseVoice once the text has a
Chinese character, Parakeet otherwise. SenseVoice takes at most 30 s per call in `transcribe.cpp`,
so D3 has to cut before that. Check the licences of SenseVoice and Fun-ASR-Nano, which are not
standard open-source ones.

**Adopt** a switch only if it beats the best single model.

## D8: word prediction

**Question.** Does predicting the next words save typing, or hide the delay while speaking?

**Steps.**

1. Build the word table with learning from the session, without a language model. Learn from the
   user's own messages and the agent's replies, and limit how much is kept.
2. Test it in the message box first, after one and two typed letters. Count keystrokes saved and
   guesses accepted.
3. Then show it after the text of D5, faintly. It is never sent, and it disappears when the next
   word differs.
4. For Mandarin, add X-ASR's predictor network where the table is weak, if D5 brings that model in.
5. If step 2 is worth keeping, let a small local base model reorder the table's guesses with 128
   words of context. It runs outside the UI thread, and a late answer is dropped.

Also try starting a session with the words of earlier ones in the same project. An earlier attempt
gave no usable result, because its control run did not match the baseline.

**Adopt if** it saves keystrokes in real use and people leave it on. A higher hit rate alone is not
enough.

## D9: smaller settings

- Threads: 1, 2, 4 and 8 on an idle machine, for clips of 2 to 60 s. The benchmark's figures
  contradict each other, probably because the host was busy.
- Capture in the browser app: `AudioWorklet` with 20 ms steps instead of `ScriptProcessor` with 85
  ms. It matters only with D5, as does sending 40 ms instead of 160 ms from the desktop app.
- Noise reduction and echo cancelling before the model. Both can remove speech, and Parakeet v2 made
  no error in the benchmark's -5 dB noise test without them.
- Int8 against Q8 and Q4 files, for memory and load time.

## Not planned

- Whisper for text while speaking: its first words are often wrong.
- The GPU for small streaming models: the wait is for audio.
- A language model that writes the continuation: 7% to 9% right.
- More tuning of the word table's parameters: 0.06 points from 1,000 tries.
- Cloud streaming services: the audio would leave the machine.
