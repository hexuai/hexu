# TurboPaseo ideas

Unscheduled proposals; the first three come from Clanker.

- **Blind model comparison:** Send one prompt/context to two models and show the answers side by side in random order. Hide provider, model and usage metadata from the comparison response until the user votes or declares a tie (answers may still identify their author). Then reveal models, latency and reported cost. Track wins/ties by task category, excluding failed or incomplete pairs.
- **Verified changes:** Give each candidate an isolated Git worktree at the same base commit, run build, tests and lint, and show diff, commands, exit codes and logs together. Apply a patch only on explicit acceptance, and recheck if the destination changed (worktrees isolate edits, not command permissions). A **Compare & Verify** view could show anonymized diffs/checks before voting, then apply the winner or discard both.
- **Last-known-good configuration:** Validate daemon configs before restart and keep the previous one until the new one is health-checked. On startup failure, restore it once, report the rejected setting or error in `tp doctor`, keep the failed edit for correction, and keep secrets out of diagnostics.
- **Agents that survive a host reboot:** Run the daemon and agents in a virtual machine, suspend it to disk before a kernel update and resume the same processes. Test libvirt first, then smolvm. For agents on the host, add a `tp reboot` that lists what would be lost and stops the daemon cleanly. See the [research, limits and test plan](agent-suspend-research.md).
