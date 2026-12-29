# TPUI as an AppImage and a Flatpak

`make tpui-appimage` and `make tpui-flatpak` in the root of the repository write both to `dist/`.
They need Rust 1.98 and Zig 0.17 or newer, the first also `mksquashfs` and the second
`flatpak-builder` with `org.freedesktop.Sdk//26.08`. Neither contains a daemon.

`zig cc` links the client against glibc 2.28, so a build from any distribution runs on those since
2018. [appimage-parts.sha256](appimage-parts.sha256) pins what else goes into the AppImage: its
runtime, and keyboard libraries that TPUI loads on X11 if the system has none.

## AppImage

It needs FUSE. Without it, set `APPIMAGE_EXTRACT_AND_RUN=1`. TPUI restarts into a new version when you
replace the file, like any other build.

## Flatpak

The [manifest](io.github.maci0.tpui.yml) lists the permissions. The sandbox is no protection: TPUI
reads all your files and starts programs outside of it. `git`, `systemctl`, `skills`, `wl-paste` and
the Chromium of browser tabs have to be installed on the computer.

What differs from other builds:

- Settings and history are in `~/.var/app/io.github.maci0.tpui`.
- Resources lists processes through a second TPUI outside the sandbox. Where that cannot run, for
  example on a system without glibc, it shows what the daemon reports instead.
- The priority of a process cannot be changed.
- After `flatpak update`, the running window stays on the old version until you restart it.

## The `tpui` command

The [tabbar skill](../skills/tabbar/SKILL.md) runs `tpui`, which neither package puts on your PATH.
Link the AppImage as `~/.local/bin/tpui`, or for the Flatpak write this to that file and make it
executable:

```sh
#!/bin/sh
exec flatpak run io.github.maci0.tpui "$@"
```
