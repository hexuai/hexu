# TurboPaseo ideas

These proposals draw on Clanker. None is scheduled.

## Blind model comparison

Send the same prompt and context to two models. Show the answers side by side
in random order, with provider names, model names and usage hidden until the
user picks a winner or declares a tie. Keep identifying metadata out of the
comparison response until then. An answer may still identify its author.

After the vote, reveal latency and reported cost alongside the models. Track
wins and ties by task category. Exclude failed or incomplete pairs from rankings.

## Verified changes

Give each candidate an isolated Git worktree at the same base commit. Run
the project's build, tests and lint there. Show the diff, commands, exit codes
and logs together. Require explicit acceptance before applying a patch and
recheck it if the destination changed. A worktree isolates edits but still
runs commands with the user's permissions.

A **Compare & Verify** view could combine both ideas. Show anonymized diffs
and check results before the vote, then let the user apply the chosen patch
or discard both.

## Last-known-good configuration

Validate a candidate daemon configuration before restart. Keep the previous
working version until the replacement passes a health check. If startup fails,
restore the working version once and report the rejected setting or startup
error in `tp doctor`. Preserve the failed edit for correction and keep secrets
out of diagnostics.
