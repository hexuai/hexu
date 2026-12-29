# Porffor releases

The [Porffor release workflow](../.github/workflows/porffor-release.yml) applies the
compiler patches, builds an archive and installer for Linux x64, macOS arm64 and x64, and Windows
x64 from the pinned Paseo and Porffor sources, verifies the checksums, installs the archive with
`tp`, and checks the installed daemon, browser assets, and speech worker. The Linux archive also
contains `tpui`; its tests run and it must start. Another job packs `tpui` as an AppImage, a Flatpak
and a macOS disk image, and starts each. The `tpui_only` option of the manual trigger runs just that
job. Pull requests that touch the native
build run the same checks. Use the manual trigger to verify a candidate; its
`compare_performance` option measures the installed archive and npm Paseo on the same
runner with the same web assets, and saves JSON results and a job summary.

Push a tag matching the pinned Paseo version, such as `v0.22.4`, to publish. Add `-N` to
release the same Paseo version again, such as `v0.22.4-1`. The archive name and
`paseo --version` keep the Paseo version.
After every platform passes verification, GitHub creates the release and attaches each archive and installer with its SHA-256 file. Only the publishing job has write access. Manage an existing release with the same tag explicitly.

The v0.20.0 build failed database startup. The SQLite binding passes standalone migration and persistent reopen through Paseo's database layer. Publication also requires the installed-daemon gate to pass.
