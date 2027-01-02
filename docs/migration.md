# Migrating from Paseo or TurboPaseo to Hexu

This guide explains how to migrate an existing **Paseo** or **TurboPaseo** installation (`paseo`, `paseo-tp`, `tp`, `tpui`, `paseo.service`) to standalone **Hexu** (`hexu`, `hexu-ui`, `hexu-server`, `hexu.service`) on **Linux**, **macOS**, and **Windows** with zero data loss, zero re-pairing, and a fast rollback path.

## What stays shared and what moves

Hexu is designed as a drop-in upgrade over your existing daemon state:

| Data | Legacy location | Hexu location | Preserved? |
| --- | --- | --- | --- |
| Daemon home (`paseo.db`, `daemon-keypair.json`, `hosts.json`, `worktrees/`, attachments, subscriptions) | `~/.paseo/` | `~/.hexu/server/paseo/`, a link to `~/.paseo/` (symlink on Linux/macOS; unprivileged NTFS junction on Windows) | Yes, shared in place |
| Desktop UI settings & client identity (`config.json`, `device-key.json`) | Linux: `~/.config/tpui/`<br>macOS: `~/Library/Application Support/tpui/`<br>Windows: `%APPDATA%\tpui\` | `~/.hexu/ui/` (or OS equivalent) | Copy explicitly in Step 3 |
| CLI settings (`config.json`) | `~/.config/turbopaseo/config.json` | `~/.hexu/config.json` | Copy explicitly in Step 3 |
| Manager memories | `~/.paseo/plugin-data/paseo-manager/memory.json` | `~/.hexu/server/paseo/plugin-data/manager/memory.json` | Yes (auto-migrated; copy in Step 3 as extra safety) |
| Manager dedicated workspace | Old project workspace or `paseo-manager` | `~/.hexu/server/paseo/plugin-data/manager/manager` (`0700`) | Created cleanly on first connect |

Because `daemon-keypair.json`, `server-id`, and `device-key.json` stay intact, your paired mobile/desktop clients and remote hosts continue working without re-pairing.

### One folder for both daemons

`~/.hexu/server/paseo` and `~/.paseo` are two names of one folder. `hexu-server` (`--home ~/.hexu/server/paseo`) and upstream `paseo` (`--home ~/.paseo`) therefore use the same database, keys, settings, worktrees, and plugins, and you can [switch between them](guides/daemon.md#switch-between-hexu-and-paseo) at any time. Only one runs at once.

- **Existing `~/.paseo`:** it stays where it is, and `~/.hexu/server/paseo` links to it.
- **New installation:** `~/.hexu/server/paseo` is the folder, and `~/.paseo` links to it for a Paseo you install later. Deleting `~/.hexu` then deletes your sessions.
- **Link of hexu 1.1.10 and older (`~/.hexu/paseo`):** `hexu install`, `hexu start`, and `hexu migrate --fix` create `~/.hexu/server/paseo` for the same folder. The old link stays for `hexu-ui`.

`hexu migrate --fix` also changes `--home ~/.paseo` in `hexu.service` or the LaunchAgent to `~/.hexu/server/paseo`.

Moving the folder itself is optional. Stop the daemon first:

```sh
hexu stop
hexu migrate --move-home --dry-run
hexu migrate --move-home --fix
hexu start
```

`~/.paseo` becomes a link to `~/.hexu/server/paseo`, so upstream `paseo` keeps working. Skip the move if agents work in `~/.paseo/worktrees`: the real path of those worktrees changes, and agents that file their sessions by real path may not find earlier ones.

---

## Pre-flight check

1. Confirm all standalone Hexu release tracks are available on [hexu.ai](https://hexu.ai) or GitHub Releases (`hexuai/hexu-cli`, `hexuai/hexu-ui`, `hexuai/hexu-server`, and `hexuai/hexu` `hexu-packages-v*` for the Linux static musl and Windows GUI installers and desktop packages).
2. Wait until no long-running agents are mid-turn, because switching the daemon service restarts port `6767` once (typically under 5 seconds):
   ```sh
   paseo agent list --status running
   ```
3. **Important if running this migration from an AI agent hosted inside the old `paseo.service`:** do not run `systemctl --user stop paseo.service` synchronously inside that agent turn, because stopping `paseo.service` can terminate the agent process before `hexu.service` starts. Run Steps 1 to 3 first, then execute Step 4 using the detached `systemd-run` wrapper shown below.

---

## Step 1: Create full safety backups

Take an online SQLite backup (safe while the daemon is running) plus a copy of your configs, keys, and service units:

### Linux / macOS

```sh
BACKUP_DIR="$HOME/hexu-migration-backup-$(date +%Y%m%d-%H%M%S)"
mkdir -p "$BACKUP_DIR/config" "$BACKUP_DIR/systemd" "$BACKUP_DIR/plugin-data"

# Consistent online SQLite backup
python3 - "$HOME/.paseo/paseo.db" "$BACKUP_DIR/paseo.db" <<'PY'
import sqlite3, sys
src = sqlite3.connect(f"file:{sys.argv[1]}?mode=ro", uri=True)
dst = sqlite3.connect(sys.argv[2])
with dst:
    src.backup(dst)
src.close()
dst.close()
print("Backed up database cleanly.")
PY

# Keys, configs, and plugin data
cp -a "$HOME/.paseo/config.json" "$BACKUP_DIR/config/paseo-config.json" 2>/dev/null || true
cp -a "$HOME/.paseo/daemon-keypair.json" "$BACKUP_DIR/config/" 2>/dev/null || true
cp -a "$HOME/.paseo/hosts.json" "$BACKUP_DIR/config/" 2>/dev/null || true
cp -a "$HOME/.paseo/plugin-data/paseo-manager" "$BACKUP_DIR/plugin-data/" 2>/dev/null || true
cp -a "$HOME/.config/tpui" "$BACKUP_DIR/config/tpui" 2>/dev/null || true
cp -a "$HOME/.config/turbopaseo" "$BACKUP_DIR/config/turbopaseo" 2>/dev/null || true
cp -a "$HOME/Library/Application Support/tpui" "$BACKUP_DIR/config/tpui-macos" 2>/dev/null || true

# Linux systemd units (if present)
cp -a "$HOME/.config/systemd/user/paseo.service" "$BACKUP_DIR/systemd/" 2>/dev/null || true
cp -a "$HOME/.config/systemd/user/paseo.service.d" "$BACKUP_DIR/systemd/" 2>/dev/null || true

echo "Backup stored at: $BACKUP_DIR"
```

### Windows (PowerShell)

```powershell
$backup = Join-Path $HOME ("hexu-migration-backup-" + (Get-Date -Format "yyyyMMdd-HHmmss"))
New-Item -ItemType Directory -Force -Path $backup | Out-Null
Copy-Item -Recurse -Force "$HOME\.paseo\config.json", "$HOME\.paseo\daemon-keypair.json", "$HOME\.paseo\hosts.json" $backup -ErrorAction SilentlyContinue
if (Test-Path "$HOME\.paseo\plugin-data\paseo-manager") {
  Copy-Item -Recurse -Force "$HOME\.paseo\plugin-data\paseo-manager" (Join-Path $backup "paseo-manager")
}
if (Test-Path "$env:APPDATA\tpui") {
  Copy-Item -Recurse -Force "$env:APPDATA\tpui" (Join-Path $backup "tpui")
}
Write-Host "Backup stored at: $backup"
```

---

## Step 2: Install standalone Hexu

### Linux & macOS

```sh
curl -fsSL https://hexu.ai/install.sh | sh
```

On Linux x64, you can alternatively download and run the 3.7 MB static musl GUI installer (`hexu-installer-linux-x64`) from [`hexu-packages-v*` Releases](https://github.com/hexuai/hexu/releases).

Verify the installed binaries:

```sh
hexu --version
hexu-ui --version
```

The installer installs `hexu`, `hexu-ui`, and `hexu-server` with precompiled built-in plugins. It links `~/.hexu/server/paseo` to an existing `~/.paseo`. For standalone downloads, see [release tracks](releases/releases.md#release-tracks).

### Windows

Download and run `hexu-installer-windows-x64.exe` from [hexu.ai](https://hexu.ai) or [`hexuai/hexu` Releases](https://github.com/hexuai/hexu/releases).

The native Windows installer:
- Verifies SHA-256 checksums for every downloaded release asset.
- Creates an unprivileged NTFS directory junction `%USERPROFILE%\.hexu\server\paseo -> %USERPROFILE%\.paseo` for an existing Paseo home, or the reverse for a new one (no Administrator rights or Developer Mode required).
- Installs `hexu.exe`, `hexu-ui.exe`, and `hexu-server.exe`, registers the `hexu://` URL handler, creates Start Menu shortcuts, and updates your user `PATH`.

---

## Step 3: Migrate UI config, client identity, CLI config, and Manager memories

`hexu-ui` reads `~/.hexu/ui/config.json` and `~/.hexu/ui/device-key.json`. Copying them from `tpui` keeps your theme, layout, remote hosts, and paired client identity intact.

### Linux

```sh
mkdir -p "$HOME/.hexu/ui" "$HOME/.paseo/plugin-data/manager"

# Copy UI settings & client keypair (avoids re-pairing remote hosts)
if [ -d "$HOME/.config/tpui" ]; then
  cp -a "$HOME/.config/tpui/device-key.json" "$HOME/.hexu/ui/" 2>/dev/null || true
  cp -a "$HOME/.config/tpui/config.json" "$HOME/.hexu/ui/" 2>/dev/null || true
fi

# Update legacy bug-report repository slug if present
if [ -f "$HOME/.hexu/ui/config.json" ]; then
  python3 - "$HOME/.hexu/ui/config.json" <<'PY'
import json, pathlib, sys
p = pathlib.Path(sys.argv[1])
cfg = json.loads(p.read_text())
br = cfg.get("bugReports")
if isinstance(br, dict) and br.get("repository") in ("maci0/turbopaseo", "maci0/paseo", "maci0/hexu", "maci0/hexu-ui", "hexuai/hexu"):
    br["repository"] = "hexuai/hexu-ui"
    p.write_text(json.dumps(cfg, indent=2) + "\n")
    print("Updated bugReports.repository -> hexuai/hexu-ui")
PY
fi

# Copy CLI settings
if [ -f "$HOME/.config/turbopaseo/config.json" ]; then
  cp -a "$HOME/.config/turbopaseo/config.json" "$HOME/.hexu/config.json"
fi

# Copy Manager memories explicitly (singular memory.json)
if [ -f "$HOME/.paseo/plugin-data/paseo-manager/memory.json" ] && \
   [ ! -f "$HOME/.paseo/plugin-data/manager/memory.json" ]; then
  cp -a "$HOME/.paseo/plugin-data/paseo-manager/memory.json" \
        "$HOME/.paseo/plugin-data/manager/memory.json"
fi
```

### macOS

Copy `~/Library/Application Support/tpui/{config.json,device-key.json}` into `~/.hexu/ui/` (and copy `~/.paseo/plugin-data/paseo-manager/memory.json` to `~/.paseo/plugin-data/manager/memory.json` if present).

### Windows (PowerShell)

```powershell
New-Item -ItemType Directory -Force -Path "$HOME\.hexu\ui", "$HOME\.paseo\plugin-data\manager" | Out-Null
if (Test-Path "$env:APPDATA\tpui\device-key.json") {
  Copy-Item "$env:APPDATA\tpui\device-key.json" "$HOME\.hexu\ui\device-key.json"
}
if (Test-Path "$env:APPDATA\tpui\config.json") {
  Copy-Item "$env:APPDATA\tpui\config.json" "$HOME\.hexu\ui\config.json"
}
if ((Test-Path "$HOME\.paseo\plugin-data\paseo-manager\memory.json") -and
    !(Test-Path "$HOME\.paseo\plugin-data\manager\memory.json")) {
  Copy-Item "$HOME\.paseo\plugin-data\paseo-manager\memory.json" "$HOME\.paseo\plugin-data\manager\memory.json"
}
```

---

## Step 4: Switch the daemon service to Hexu

### Linux (`systemd --user`)

If you are running in a normal terminal outside `paseo.service`:

```sh
# 1. Stop and disable legacy paseo.service
systemctl --user disable --now paseo.service 2>/dev/null || true

# 2. Install hexu.service
hexu service install

# 3. Preserve any custom memory drop-in limits from paseo.service.d
if [ -f "$HOME/.config/systemd/user/paseo.service.d/memory.conf" ]; then
  mkdir -p "$HOME/.config/systemd/user/hexu.service.d"
  cp -a "$HOME/.config/systemd/user/paseo.service.d/memory.conf" \
        "$HOME/.config/systemd/user/hexu.service.d/memory.conf"
fi

# 4. Reload and start hexu.service
systemctl --user daemon-reload
systemctl --user enable --now hexu.service
```

If an agent hosted by `paseo.service` runs this cutover, run the steps above inside a detached transient unit so stopping `paseo.service` does not abort the cutover mid-way:

```sh
systemd-run --user --unit=hexu-cutover-once --collect /bin/sh -lc '
  set -e
  systemctl --user disable --now paseo.service 2>/dev/null || true
  "$HOME/.local/bin/hexu" service install
  if [ -f "$HOME/.config/systemd/user/paseo.service.d/memory.conf" ]; then
    mkdir -p "$HOME/.config/systemd/user/hexu.service.d"
    cp -a "$HOME/.config/systemd/user/paseo.service.d/memory.conf" \
          "$HOME/.config/systemd/user/hexu.service.d/memory.conf"
  fi
  systemctl --user daemon-reload
  systemctl --user enable --now hexu.service
'
```

### macOS (`launchd`)

```sh
# Stop any running legacy Paseo daemon
paseo stop 2>/dev/null || true
hexu service install
hexu start
```

### Windows sign-in tasks

Run `hexu migrate --dry-run` to inspect enabled sign-in tasks that launch Paseo. Apply the reported `schtasks.exe /Change ... /Disable` command in PowerShell for the task you are replacing. If task inspection is unavailable, find the sign-in task in Task Scheduler by checking its **Actions** tab, then disable it there. Keep the task for rollback.

Stop the legacy daemon, register the Hexu sign-in task, and start Hexu:

```powershell
paseo daemon stop
hexu service install
hexu start
```

If the `hexu` task already exists, use `hexu service enable` in place of `hexu service install`. To restore Paseo, stop Hexu with `hexu stop`, disable its sign-in task with `hexu service disable`, then use the `/Enable` command shown in the migration report or enable the previous task in Task Scheduler. Start Paseo with `paseo daemon start`.

#### Restore the original Alias plugin

After switching to upstream Paseo, Doctor may report missing entry points for Hexu’s bundled `alias` plugin. Upstream Paseo 0.23.3 loads the original `paseo-alias` source, which has TypeScript entry points and uses the legacy settings file.

1. Stop the daemon using the shared home. Find the home in `hexu status` and make a copy of its `config.json`.
2. Use the original `paseo-alias` checkout with `index.server.ts` and `index.client.tsx`. If you need a source copy, extract [Alias v0.2.1](https://github.com/maci0/paseo-alias/tree/v0.2.1) outside the shared `plugins` directory.
3. In `config.json`, set `plugins.alias.enabled` to `false` and add or restore a `paseo-alias` entry under `plugins`. Set its `source` to `directory`, its `path` to the absolute checkout path, and its `enabled` field to `true`. Keep the other plugin entries and `pluginsEnabled` value. On Windows, use forward slashes in the JSON path or escape each backslash.
4. Start upstream Paseo on the shared home. Run `paseo plugin ls paseo-alias` and check that its status is `running`. Alias reads `plugin-settings/paseo-alias/aliases.json` in place. Keep that file and `plugin-settings/alias/aliases.json` where they are. Use the configuration change for this handoff because upstream Paseo can delete settings when you remove a plugin.

To switch back, stop Paseo and restore the two Alias entries from the saved configuration before starting Hexu. Keep any unrelated configuration changes made since the backup.

---

## Step 5: Verify everything works

Run a quick health check:

```sh
hexu status
hexu doctor
```

Confirm:
1. `hexu status` reports your original `server-id` online on port `6767`.
2. Open `hexu-ui` (`open -a hexu` on macOS). All existing workspaces, agents, conversation histories, and paired remote hosts appear without re-pairing.
3. Bundled plugins start cleanly with zero runtime native compilation (`~/.hexu/server/paseo/native-plugins` stays empty).
4. Open Manager chat and confirm your saved memories from `~/.hexu/server/paseo/plugin-data/manager/memory.json` are present.
5. Check the [installed gateway release](releases/releases.md#release-tracks) in `hexu status`. Experimental plugins (`shared-board`, `agent-freeze`) and `parquet` remain off by default until you enable them.

---

## Step 6: Clean up legacy files (only after Step 5 passes)

Preview what `hexu migrate` plans to remove, then apply once verified:

```sh
hexu migrate --dry-run
hexu migrate --apply
```

On Linux, you can also remove leftover legacy launchers, desktop entries, and old service units once confirmed unused:

```sh
rm -f "$HOME/.local/bin/paseo-tp" "$HOME/.local/bin/tp" "$HOME/.local/bin/tpui" \
      "$HOME/.local/share/applications/turbopaseo.desktop"
rm -rf "$HOME/.local/opt/turbopaseo" "$HOME/.config/tpui" "$HOME/.config/turbopaseo" \
       "$HOME/.config/systemd/user/paseo.service" "$HOME/.config/systemd/user/paseo.service.d"
systemctl --user daemon-reload
update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
```

---

## Optional: Use the Hexu Community Plugin Registry

Hexu maintains a SHA-pinned, screenshot-verified, security-audited community plugin registry at [hexuai.github.io/hexu-plugins](https://hexuai.github.io/hexu-plugins/) ([source](https://github.com/hexuai/hexu-plugins)), with a themed catalog at [hexu.ai/plugins](https://hexu.ai/plugins/) supporting one-click `hexu://plugin/install/<owner>/<slug>` links (opening an in-app review confirmation dialog in `hexu-ui-v1.1.17+`).

To point your local daemon at it, set `PASEO_PLUGIN_REGISTRY` in the daemon environment and restart:

```sh
# Example for Linux systemd user service
mkdir -p "$HOME/.config/systemd/user/hexu.service.d"
cat > "$HOME/.config/systemd/user/hexu.service.d/registry.conf" <<'EOF'
[Service]
Environment=PASEO_PLUGIN_REGISTRY=https://hexuai.github.io/hexu-plugins
EOF
systemctl --user daemon-reload
systemctl --user restart hexu.service
```

Then install community plugins by ID and restart the daemon so it loads them:

```sh
hexu plugin add <owner>/<slug>
hexu restart
```

Note that `alias`, `subscriptions`, and `yolo` are already built into `hexu-server` and enabled by default, so you do not need to install a second copy unless you want to override them with a custom source checkout.

---

## Emergency rollback

Because `~/.paseo` still leads to the same `paseo.db`, also after `--move-home`, and you backed up configs and service units in Step 1, rolling back on Linux takes seconds:

```sh
BACKUP_DIR="$(ls -dt "$HOME"/hexu-migration-backup-* | head -n 1)"

systemctl --user disable --now hexu.service
cp -a "$BACKUP_DIR/systemd/paseo.service" "$HOME/.config/systemd/user/"
cp -a "$BACKUP_DIR/systemd/paseo.service.d" "$HOME/.config/systemd/user/" 2>/dev/null || true
cp -a "$BACKUP_DIR/config/paseo-config.json" "$HOME/.paseo/config.json" 2>/dev/null || true
systemctl --user daemon-reload
systemctl --user enable --now paseo.service
```

Only restore `$BACKUP_DIR/paseo.db` if the live database itself were damaged; during normal rollback, keep the live `paseo.db` so recent messages are preserved.
