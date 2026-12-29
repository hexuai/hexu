# TurboPaseo ideas

Unscheduled proposals drawn from Clanker.

- **Blind model comparison:** Send one prompt/context to two models and show answers side by side in random order, hiding provider, model, and usage metadata from the comparison response until the user votes or declares a tie (answers may still identify their author). Reveal models, latency, and reported cost after voting; track wins/ties by task category, excluding failed or incomplete pairs.
- **Verified changes:** Give each candidate an isolated Git worktree at the same base commit and run build, tests, and lint; show diff, commands, exit codes, and logs together. Require explicit acceptance before applying a patch and recheck if the destination changed (worktrees isolate edits, not user command permissions). A **Compare & Verify** view could combine both: show anonymized diffs/checks before voting, then apply the winner or discard both.
- **Last-known-good configuration:** Validate candidate daemon configs before restart and keep the previous working version until health-checked. On startup failure, restore the working version once, report the rejected setting or startup error in `tp doctor`, preserve the failed edit for correction, and keep secrets out of diagnostics.
