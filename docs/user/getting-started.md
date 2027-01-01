# Getting started

Install and verify hexu in under five minutes. Already running a daemon? [Connect directly](#connect-to-an-existing-backend) or [isolate a trial](../guides/daemon.md#side-by-side-trial) with separate `HEXU_PREFIX`, `PASEO_HOME` and `PASEO_LISTEN`.

## Install hexu

Installers verify SHA-256 before replacing files. You can rerun them.

### Linux x64 and macOS 13+

Install `hexu`, `hexu-server` and `hexu-ui`.

```sh
curl -fsSL https://hexu.ai/install.sh | sh
```

If the installer reports no server release for your system, it installs the rest. Run `hexu install` when one ships.

Start and check the local daemon.

```sh
hexu start
hexu status
```

Launch `hexu-ui` (`open -a hexu` on macOS). [Desktop-only packages](../guides/hexu-ui.md#install-or-build) include AppImage, Flatpak and universal macOS DMG.

### Windows x64

[Download](../../README.md#windows-x64) `hexu-installer-windows-x64.exe` and its `.sha256`. Run the installer to update user `PATH`, register Start Menu shortcuts and `hexu://` links, and launch `hexu-ui`.

For scripts, use `hexu-installer-windows-x64.exe --yes --headless` with optional `--dir <path>` and `--no-launch`, or [install directly with `hexu-windows-x64.exe`](../guides/daemon.md#installation).

## First launch: setup wizard

1. Choose a [settings level and workflow](../guides/hexu-ui.md#setup-wizard).
2. Connect locally or remotely, install and start the server, or skip for offline browsing.
3. Review detected tools. Reuse local sign-ins or sign in again.
4. Choose a theme, **Playful** or **Calm** feel, and optional local dictation model.

## If something goes wrong

- **`Could not reach https://github.com` or `cannot reach`**. Check connectivity. For proxies, set `HTTPS_PROXY` or `ALL_PROXY` (`http://`, `https://`, `socks5://`, `socks5h://`).
- **Certificate `is not trusted`**. For TLS inspection, add your organization’s root certificate to the system store or set `SSL_CERT_FILE` to its path. Retry.
- **`GitHub is limiting requests`, HTTP 403/429**. Retry after a few minutes.
- **`127.0.0.1:6767` busy**. Usually Paseo or TurboPaseo. Preview with `hexu migrate --dry-run`, quit the old daemon or stop its service (`systemctl --user stop paseo.service`).
- **Headless, container or no systemd**. Run `hexu start`, then [`hexu pair`](cli-and-hosts.md#pairing-mobile-devices-hexu-pair).
- **Windows launch or replacement failure**. Wait for antivirus scanning or allow the file. Close running hexu programs and select **Retry**.

## Connect to an existing backend

Choose **Connect** in `hexu-ui` or run `hexu-ui --url ws://<host>:<port>/ws`. Local or remote `hexu-server`, [custom backends](../reference/backends.md) and Paseo require no migration.

`~/.hexu` (`HEXU_HOME`) holds launcher and UI state. Backend data lives under `~/.hexu/server/<backend>`. For [Paseo](../reference/paseo-compatibility.md), `~/.hexu/server/paseo` and `~/.paseo` are one folder.

[Switch installations](../guides/daemon.md#switch-between-hexu-and-paseo) or preview conflicts with `hexu migrate --dry-run` before `hexu migrate`.

## Next steps

[Desktop](desktop-app.md) · [CLI and remote hosts](cli-and-hosts.md) · [Plugins](plugins.md) · [Skills](skills.md)
