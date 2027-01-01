# Getting started

Install hexu, start a local daemon or connect to an existing backend, and verify your setup in under five minutes.

## Install hexu

### Linux x64 and macOS 13+

Run the verified shell installer to install `hexu`, `hexu-server`, and `hexu-ui`:

```sh
curl -fsSL https://hexu.ai/install.sh | sh
```

If no `hexu-server` release is published for your system, the script installs the rest and says so. Run `hexu install` once one is published.

Start the local daemon and check its health:

```sh
hexu start
hexu status
```

Launch `hexu-ui` (`open -a hexu` on macOS). For desktop-only packages (AppImage, Flatpak, universal macOS DMG), see [desktop installation](../guides/hexu-ui.md#install-or-build).

### Windows x64

1. Download `hexu-installer-windows-x64.exe` and its `.sha256` file using the [Windows download link](../../README.md#windows-x64) and run it for guided installation (verifies downloads, adds `hexu` to user `PATH`, registers Start Menu shortcuts and `hexu://` links, and launches `hexu-ui`).
2. For scripted or headless installs, pass `hexu-installer-windows-x64.exe --yes --headless` (optional `--dir <path>` and `--no-launch`), or download `hexu-windows-x64.exe` directly and run `hexu install`.

## First launch: setup wizard

On first start, `hexu-ui` opens the [setup wizard](../guides/hexu-ui.md#setup-wizard):

1. Pick a settings level (**Simple**, **Standard**, **Expert**, or **Experimental**) and workflow profile.
2. Connect to a running local daemon, install and start `hexu-server`, connect to a remote host, or skip for offline browsing.
3. Review detected coding tools (`PATH`, Homebrew, winget, MSYS2) and reuse existing local sign-ins or sign in fresh.
4. Pick a theme, **Feel** (**Playful** or **Calm**), and optional local dictation model.

## If something goes wrong

Every installer can be run again. Downloads are checked against their SHA-256 sums before they replace anything.

| Symptom | What to do |
| --- | --- |
| `Could not reach https://github.com` or `cannot reach` | Check the connection. Behind a proxy, set `HTTPS_PROXY` or `ALL_PROXY` (`http://`, `https://`, `socks5://`, or `socks5h://`). |
| A certificate `is not trusted` | A proxy is inspecting TLS. Add your organization's root certificate to the system store, or name its file in `SSL_CERT_FILE`, then retry. |
| `GitHub is limiting requests` or `HTTP 403`/`429` | Wait a few minutes and run it again. |
| `hexu start` reports that `127.0.0.1:6767` is already used | An older Paseo or TurboPaseo daemon usually holds it. Quit it, run `systemctl --user stop paseo.service`, or preview a move with `hexu migrate`. |
| Server without a screen, container, or no systemd | Run `hexu start`, then `hexu pair` to connect from another device. |
| Windows: a downloaded program does not start or cannot be replaced | Let the antivirus finish scanning or allow the file, close running hexu programs, then choose **Retry**. |

## Connect to an existing backend

`hexu-ui` connects to local or remote `hexu-server` hosts, custom [backends](../reference/backends.md), or an existing Paseo daemon without migration. Open `hexu-ui`, click **Connect**, or pass `hexu-ui --url ws://<host>:<port>/ws`.

- **Shared state layout:** hexu stores its own launcher and UI state under `~/.hexu` (`HEXU_HOME`), and per-backend data under `~/.hexu/<backend>`. For the `hexu-paseo` backend, `~/.hexu/paseo` links to `~/.paseo` for interop with upstream Paseo.
- **Side-by-side trial:** Test without touching an existing installation by setting isolated `HEXU_PREFIX`, `PASEO_HOME`, and `PASEO_LISTEN` variables. See [side-by-side trial](../guides/daemon.md#side-by-side-trial).
- **Migrate or switch:** Preview conflicts with `hexu migrate --dry-run` before running `hexu migrate`, or switch back and forth cleanly. See [daemon migration and switching](../guides/daemon.md#switch-between-hexu-and-paseo) and [Paseo backend compatibility](../reference/paseo-compatibility.md).

## Next steps

- [Desktop app guide](desktop-app.md): workspaces, split panes, Desktop/CUA tab, Manager, Hive, and themes
- [CLI and remote hosts](cli-and-hosts.md): `hexu ssh`, `hexu service`, resource limits, and diagnostics
- [Plugins](plugins.md) and [Skills](skills.md): extend your workspace with bundled or repository tools
