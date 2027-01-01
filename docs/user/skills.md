# Skills

Manage coding agents’ local `SKILL.md` directories offline or from Git.

## CLI workflow (`hexu skills`)

```sh
hexu skills list --json
hexu skills install hexu-ui-plugin  # bundled, into ~/.agents/skills
hexu skills update --check          # preview
hexu skills update
hexu skills list                    # verify removal paths
hexu skills remove hexu-ui-plugin
```

To install all skills from a local source directory into a custom destination:

```sh
hexu skills install --all --from ./skills --dir ~/.config/agents/skills
```

See [bundled skills, Git sources, custom destinations and `--all`](../guides/daemon.md#manage-local-skills).

## Desktop workflow (`hexu-ui`)

Check **Doctor** for outdated copies. Open [**Settings → Skills**](../guides/hexu-ui.md#skills) to install desktop and daemon skills, browse folders or update outdated copies. Desktop updates back up edits to `.hexu-ui-backup-<name>-<timestamp>/original`.

## Safety and edit protection

The CLI rejects symlinks during changes. [File hashes](../guides/daemon.md#manage-local-skills) protect edits. Install/update skip them (`skipped_user`), removal refuses them. **Review changes before `--force`.** Reload agent skills after changes.
