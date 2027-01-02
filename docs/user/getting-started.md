# Getting started

Install and verify hexu on Linux, macOS, or Windows. If you already run a daemon, [connect directly](#connect-to-an-existing-backend) or [start a trial in a separate home](../guides/daemon.md#side-by-side-trial).

## Install hexu

Installers verify SHA-256 checksums before replacing files. You can rerun them safely.

### Linux x64 and macOS 13+

Install `hexu`, `hexu-server`, and `hexu-ui` with the shell installer:

```sh
curl -fsSL https://hexu.ai/install.sh | sh
```

Follow the printed shell setup commands before running `hexu`. For a custom install, put its `bin` directory on your `PATH` so your shell selects that install's `hexu` command.

On **Linux x64**, you can also download the standalone 3.7 MB statically linked musl GUI installer (`hexu-installer-linux-x64` and its `.sha256` file) from [`hexu-packages-v*` Releases](https://github.com/hexuai/hexu/releases):

```sh
sha256sum -c hexu-installer-linux-x64.sha256
chmod +x ./hexu-installer-linux-x64
./hexu-installer-linux-x64
```

`hexu-installer-linux-x64` renders a native Wayland or X11 window with zero shared-library dependencies and falls back to headless terminal mode automatically when no display is reachable. It accepts `--yes`, `--headless`, `--no-launch`, and `--dir <path>`.

If an installer reports that a server build is unavailable, use the desktop app to [connect to an existing backend](#connect-to-an-existing-backend), or run the printed retry command once a build ships.

If you installed a local server, open Hexu and follow the setup wizard. For terminal-only setup, start the daemon and check its status:

```sh
hexu start
hexu status
```

Launch `hexu-ui` on Linux, or open Hexu from Applications on macOS. [Desktop-only packages](../guides/hexu-ui.md#install-or-build) include AppImage, Flatpak, and universal macOS DMG from `hexu-packages-v*`.

### Windows x64

Download `hexu-installer-windows-x64.exe` and its `.sha256` file from the same [`hexu-packages-v*` release](https://github.com/hexuai/hexu/releases). In PowerShell, open the download folder and compare the hashes before running the installer:

```powershell
$file = '.\hexu-installer-windows-x64.exe'
$expected = ((Get-Content -LiteralPath "${file}.sha256" -Raw -ErrorAction Stop).Trim() -split '\s+')[0]
$actual = (Get-FileHash -LiteralPath $file -Algorithm SHA256 -ErrorAction Stop).Hash
$actual -eq $expected
```

If the comparison returns `True`, run the installer. Setup adds Hexu to your user `PATH` and Start menu and registers `hexu://` links. Use **Launch hexu** when setup finishes. If the hashes differ, download both files again from the same release.

For the standalone desktop app, use `hexu-ui-windows-x64.exe` and its `.sha256` file in the same check. If the hashes match, open the app directly.

To install from PowerShell without opening Hexu afterward, run this from the folder containing the installer:

```powershell
.\hexu-installer-windows-x64.exe --yes --headless --no-launch
```

Use `--dir` with a quoted folder path to choose a different location. Open a new terminal to use the `hexu` command. See [command-line installation](../guides/daemon.md#installation) if you already have the CLI binary.

## First launch: setup wizard

1. Choose a [settings level and workflow](../guides/hexu-ui.md#setup-wizard).
2. Connect locally or remotely, install and start the server, or skip for offline browsing.
3. Review detected tools. Reuse local sign-ins or sign in again.
4. Optionally select built-in **Connectors** (`Connect your tools`, skippable) to stage read-only, lazy-on-demand MCP integrations.
5. Choose a theme, **Playful** or **Calm** feel, and optional local dictation model.

## If something goes wrong

- **`Could not reach https://github.com` or `cannot reach`:** Check connectivity. For proxies, set `HTTPS_PROXY` or `ALL_PROXY` (`http://`, `https://`, `socks5://`, `socks5h://`).
- **Certificate `is not trusted`:** For TLS inspection, add your organization's root certificate to the system store or set `SSL_CERT_FILE` to its path. Retry.
- **`GitHub is limiting requests`, HTTP 403/429:** Retry after a few minutes.
- **`127.0.0.1:6767` busy:** Usually Paseo or TurboPaseo. Preview with `hexu migrate --dry-run`, quit the old daemon, or stop its service (`systemctl --user stop paseo.service`).
- **Headless, container, or no systemd:** Run `hexu start`, then follow [the relay or direct connection steps](cli-and-hosts.md#pairing-mobile-devices-hexu-pair).
- **Windows install folder is unwritable:** Select **Change folder** on the error screen, choose a folder you can write to, and review it before selecting **Install**.
- **Windows file replacement failure:** Close running Hexu programs and select **Retry**. If antivirus is scanning the file, wait for it to finish.
- **Windows setup reports warnings:** Select **Copy details** to see the full list. If Windows could not update your user `PATH`, add the installation's `bin` folder to it and open a new terminal.
- **Hexu does not open after installation:** Check the launch error, then select **Launch hexu** again or open it later from the Start menu.

## Connect to an existing backend

In the desktop setup wizard, choose **Connect to another computer**. In the browser client, open **Setup wizard** from the Command Center, then choose **Enter a server address or pairing link** on the connection step. You can also connect later in **Settings > Connection**. Paste the daemon's pairing link or enter its `ws://` or `wss://` address. If Hexu says the relay address is missing its key, copy the complete pairing link from the host and try again.

For the default listener on this computer, you can also run:

```sh
hexu-ui --url ws://127.0.0.1:6767/ws
```

For another computer, use its configured endpoint, [connect over SSH](cli-and-hosts.md#remote-hosts-over-ssh-hexu-ssh), or [pair a phone](cli-and-hosts.md#pairing-mobile-devices-hexu-pair). Local or remote `hexu-server`, [custom backends](../reference/backends.md), and Paseo require no migration.

`~/.hexu` (`HEXU_HOME`) holds launcher and UI state. Backend data lives under `~/.hexu/server/<backend>`. For [Paseo](../reference/paseo-compatibility.md), `~/.hexu/server/paseo` and `~/.paseo` are one folder.

[Switch installations](../guides/daemon.md#switch-between-hexu-and-paseo) or preview conflicts with `hexu migrate --dry-run` before `hexu migrate`.

## Next steps

[Desktop](desktop-app.md) · [CLI and remote hosts](cli-and-hosts.md) · [Plugins](plugins.md) · [Skills](skills.md)
