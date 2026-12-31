# TurboPaseo ideas

Unscheduled proposals:

- **Blind model comparison:** Send 1 prompt/context to 2 models; display randomized side-by-side answers, hiding provider/model/usage metadata until vote/tie (text may still hint author); then reveal models, latency, cost. Track wins/ties by task category, excluding failed/incomplete pairs.
- **Verified changes:** Run each candidate in an isolated Git worktree at the same base commit (build, tests, lint); show diff, commands, exit codes, logs. Apply only on explicit acceptance after rechecking destination drift (worktrees isolate files, not command permissions). Optional **Compare & Verify**: anonymized diffs/checks pre-vote, then apply winner or discard both.
- **Last-known-good config:** Validate daemon configs pre-restart, keep previous config until health-checked, auto-restore once on failure, report rejected setting/error in `tp doctor`, preserve failed edit for fixing, exclude secrets from diagnostics.
- **Reboot-surviving agents:** Suspend KVM VM holding daemon/agents pre-kernel-update (test libvirt, then smolvm); for host agents, add `tp reboot` listing losses and stopping cleanly ([research & test plan](agent-suspend-research.md)).

[Research and roadmaps](../README.md#architecture-and-research)
