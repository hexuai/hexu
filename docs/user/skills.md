# Skills

Manage local `SKILL.md` directories for coding agents offline or from Git repositories using `hexu skills` or **Settings → Skills** in `hexu-ui`.

## CLI workflow (`hexu skills`)

```sh
# Inspect installed copies and offline bundled skills
hexu skills list --json

# Install one bundled skill (or --all) to ~/.agents/skills
hexu skills install hexu-ui-plugin

# Install from a local directory or Git repository into a custom target
hexu skills install --from ./skills --dir ~/.config/agents/skills

# Check for pending updates without modifying files, then apply
hexu skills update --check
hexu skills update

# Remove a skill after reviewing its paths with `hexu skills list`
hexu skills remove hexu-ui-plugin
```

## Desktop workflow (`hexu-ui`)

Open **Settings → Skills** (or inspect **Doctor**) to install desktop skills and daemon built-in skills, open their folders, and update outdated copies. Updating from `hexu-ui` backs up modified copies to `.hexu-ui-backup-<name>-<timestamp>/original`.

## Safety and edit protection

- `hexu` records installed file hashes in managed-file metadata (`.paseo-managed-files.json` / `.hexu-managed-files.json`) so local edits are detected before overwrites.
- Install and update report edited copies as `skipped_user`; removal refuses edited copies unless you explicitly pass `--force` after reviewing local changes.
- Symlinked skill directories and files are rejected during modification.
- Reload agent skills after installing, updating, or removing a skill.

For detailed flag behavior and the full bundled skill list, see [manage local skills](../guides/daemon.md#manage-local-skills) and [desktop skills](../guides/hexu-ui.md#skills).
