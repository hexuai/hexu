# TPUI as an AppImage and a Flatpak

`make tpui-appimage` and `make tpui-flatpak` in the root of the repository write both to `dist/`.
They need Rust 1.98 and Zig 0.17 or newer, the first also `mksquashfs` and the second
`flatpak-builder` with `org.freedesktop.Sdk//26.08`. Neither contains a daemon.

`zig cc` links the client against glibc 2.28, so a build from any distribution runs on those since
2018. It carries keyboard libraries that it loads on X11 if the system has none.
[parts.sha256](parts.sha256) pins them and the runtime of the AppImage.

## AppImage

It needs FUSE. Without it, set `APPIMAGE_EXTRACT_AND_RUN=1`. An update replaces the file, so TPUI has to
be allowed to write to its folder. TPUI also restarts when you replace the file yourself.

TPUI's built-in SHA-256 self-updater is authoritative for the AppImage: it checks GitHub Releases,
verifies `tpui-linux-x64.AppImage.sha256`, probes the replacement binary, swaps the file atomically,
and clears inherited AppImage runtime variables (`APPIMAGE`, `APPDIR`, `ARGV0`, `OWD`) before execing
the replacement. Standard AppImage `.upd_info` metadata is intentionally omitted because releases do
not publish `.zsync` files.

## Flatpak

The [manifest](io.github.maci0.tpui.yml) lists the permissions. The sandbox is no protection: TPUI
reads all your files and starts programs outside of it. `git`, `gh`, `systemctl`, `skills`, `wl-paste`
and the Chromium of browser tabs have to be installed on the computer.

What differs from other builds:

- Settings and history are in `~/.var/app/io.github.maci0.tpui`.
- Resources lists processes through a second TPUI outside the sandbox. Where that cannot run, for
  example on a system without glibc, it shows what the daemon reports instead.
- The priority of a process cannot be changed.
- If the daemon has a `/tmp`, `/var/tmp` or `~/.cache` of its own, **Scratch files** lists the
  computer's folder instead.
- An update runs `flatpak install --user` on the computer. If TPUI is installed for all users, it only
  says that there is a new release. Install that with `sudo flatpak install --system <file>`.
  TPUI restarts within 30 minutes of an update that you install yourself.

## The `tpui` command

The [tabbar skill](../skills/tabbar/SKILL.md) runs `tpui`, which neither package puts on your PATH.
Link the AppImage as `~/.local/bin/tpui`, or for the Flatpak write this to that file and make it
executable:

```sh
#!/bin/sh
exec flatpak run io.github.maci0.tpui "$@"
```
