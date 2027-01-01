# Linux packages

From `packaging/`, put the verified `hexu-ui-linux-x64` and
`hexu-ui-linux-x64-licenses.txt` side by side. Set `UI_VERSION` to the
three-part binary version. Run `bash linux/package.sh AppImage` with
squashfs-tools or `bash linux/package.sh flatpak` with flatpak-builder
and the Freedesktop 26.08 SDK and Platform installed. Use a disposable
user for the Flatpak check because it installs the bundle.

The release workflow builds both formats independently. A dispatch from
a branch only stages artifacts. Publish from an existing
`hexu-packages-vX.Y.Z` tag matching the UI release, including any revision.
