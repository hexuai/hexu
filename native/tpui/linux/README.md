# TPUI as an AppImage and a Flatpak

Repo root: `make tpui-appimage`/`make tpui-flatpak` write `dist/` (no daemon). Needs Rust 1.98+, Zig 0.17+, `mksquashfs` (AppImage) or `flatpak-builder`+`org.freedesktop.Sdk//26.08` (Flatpak). `zig cc` targets glibc 2.28 (2018+ distros) and bundles fallback X11 keyboard libs; [parts.sha256](parts.sha256) pins them+AppImage runtime.

## AppImage

Needs FUSE (or `APPIMAGE_EXTRACT_AND_RUN=1`), writable dir for updates; restarts after manual replace. Self-updater verifies `tpui-linux-x64.AppImage.sha256`, probes, swaps atomically, clears `APPIMAGE`/`APPDIR`/`ARGV0`/`OWD` before exec. No `.upd_info` (no `.zsync`).

## Flatpak

[Manifest](io.github.maci0.tpui.yml) grants full file/exec access (unsandboxed). Host needs `git`/`gh`/`systemctl`/`skills`/`wl-paste`/Chromium (browser tabs). Differences:
- State/history: `~/.var/app/io.github.maci0.tpui`.
- Resources spawns unsandboxed TPUI (else daemon report, e.g. non-glibc); cannot change process priority.
- **Scratch files** lists host dirs even when daemon mounts private `/tmp`/`/var/tmp`/`~/.cache`.
- Self-update runs `flatpak install --user`; system installs notify only (`sudo flatpak install --system <file>`). Manual updates restart within 30 min.

## The `tpui` command

Neither puts `tpui` on PATH (needed by [tabbar skill](../skills/tpui-tabbar/SKILL.md)). Symlink AppImage to `~/.local/bin/tpui` or use executable wrapper:
```sh
#!/bin/sh
exec flatpak run io.github.maci0.tpui "$@"
```
