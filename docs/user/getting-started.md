# Getting started

Install and verify hexu in under five minutes. Already running a daemon? [Connect directly](#connect-to-an-existing-backend) or [isolate a trial](../guides/daemon.md#side-by-side-trial) with separate `HEXU_PREFIX`, `PASEO_HOME` and `PASEO_LISTEN`.

## Install hexu

Installers verify SHA-256 before replacing files. You can rerun them.

### Linux x64 and macOS 13+

Install `hexu`, `hexu-server` and `hexu-ui`.

```sh
curl -fsSL https://hexu.ai/install.sh | sh
```

Follow the printed shell setup commands before running `hexu`. For a custom install, keep the same `HEXU_PREFIX` in shells where you use it. If the installer reports that a server build is unavailable, save the printed retry command and run it once a build ships.

Start and check the local daemon.

```sh
hexu start
hexu status
```

Launch `hexu-ui` (`open -a hexu` on macOS). [Desktop-only packages](../guides/hexu-ui.md#install-or-build) include AppImage, Flatpak and universal macOS DMG.

### Windows x64

[Download](../../README.md#windows-x64) `hexu-installer-windows-x64.exe` and its `.sha256` file from the same release. In PowerShell, open the download folder and compare the hashes before running the installer.

```powershell
$expected = (Get-Content .\hexu-installer-windows-x64.exe.sha256 -Raw).Trim().Split(' ')[0]
$actual = (Get-FileHash .\hexu-installer-windows-x64.exe -Algorithm SHA256).Hash
$actual -eq $expected
```

If the comparison returns `True`, run the installer. It updates your `PATH`, registers the Start Menu shortcut and `hexu://` links, and opens Hexu.

To install from PowerShell without opening Hexu afterward, run this from the
folder containing the installer.

```powershell
.\hexu-installer-windows-x64.exe --yes --headless --no-launch
```

Use `--dir` with a quoted folder path to choose a different location. Open a
new terminal to use the `hexu` command. See [CLI-only installation](../guides/daemon.md#installation)
if you already have the CLI binary.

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
- **Headless, container or no systemd**. Run `hexu start`, then follow [the relay or direct connection steps](cli-and-hosts.md#pairing-mobile-devices-hexu-pair).
- **Windows install folder is unwritable**. Select **Change folder** on the error screen, choose a folder you can write to, and review it before selecting **Install**.
- **Windows file replacement failure**. Close running Hexu programs and select **Retry**. If antivirus is scanning the file, wait for it to finish.
- **Windows setup reports warnings**. Select **Copy details** to see the full list. If Windows could not update your user PATH, add the installation’s `bin` folder to it and open a new terminal.
- **Hexu does not open after installation**. Check the launch error, then select **Launch hexu** again or open it later from the Start menu.

## Connect to an existing backend

Choose **Connect** in `hexu-ui` and enter the daemon's WebSocket address.
For the default listener on this computer, you can also run:

```sh
hexu-ui --url ws://127.0.0.1:6767/ws
```

For another computer, use its configured endpoint, [connect over SSH](cli-and-hosts.md#remote-hosts-over-ssh-hexu-ssh), or [pair a phone](cli-and-hosts.md#pairing-mobile-devices-hexu-pair).
Local or remote `hexu-server`, [custom backends](../reference/backends.md) and Paseo require no migration.

`~/.hexu` (`HEXU_HOME`) holds launcher and UI state. Backend data lives under `~/.hexu/server/<backend>`. For [Paseo](../reference/paseo-compatibility.md), `~/.hexu/server/paseo` and `~/.paseo` are one folder.

[Switch installations](../guides/daemon.md#switch-between-hexu-and-paseo) or preview conflicts with `hexu migrate --dry-run` before `hexu migrate`.

## Next steps

[Desktop](desktop-app.md) · [CLI and remote hosts](cli-and-hosts.md) · [Plugins](plugins.md) · [Skills](skills.md)
