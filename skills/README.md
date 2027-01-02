# hexu skills

canonical names, owners, and legacy aliases. `hexu-skills-api` maps each alias to its canonical name.

## orchestration

owned by `hexu/skills`.

- `hexu`: cli, hosts, workspaces, agents, delegation. alias `paseo`.
- `hexu-advisor`: one second-opinion agent. alias `paseo-advisor`.
- `hexu-board`: workspace board coordination. alias `paseo-board`.
- `hexu-committee`: two-agent planning. alias `paseo-committee`.
- `hexu-handoff`: transfer a task to a fresh agent. alias `paseo-handoff`.
- `hexu-help`: setup, config, logs, troubleshooting. alias `paseo-help`.
- `hexu-plugin`: daemon plugin sdk, install, publish. alias `paseo-plugin`.

## manager

owned by `hexu/skills`.

- `hexu-manager`: manager ops, plugin summaries, connected window control. no legacy skill alias.

## ui

owned by `hexu-ui/skills`.

- `hexu-ui`: desktop client features. no legacy skill alias.
- `hexu-ui-plugin`: native plugin rendering. no legacy skill alias.
- `hexu-ui-tabbar`: open tab groups. no legacy skill alias.
- `hexu-ui-bug-triage`: crash and bug diagnosis. no legacy skill alias.
- `hexu-ui-bug-fix`: diagnosed bug fix and pr text. no legacy skill alias.
- `hexu-tidy`: names and missing project icons. alias `paseo-tidy`.

legacy `paseo` and `paseo-*` installs remain valid. managed files may live in `.paseo-managed-files.json`.
