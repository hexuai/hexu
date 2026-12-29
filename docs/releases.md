# Porffor releases

The [Porffor release workflow](../.github/workflows/porffor-release.yml) applies the
compiler patches, builds `tp` and `paseo-tp` for Linux x64, macOS arm64 and x64, and Windows
x64 from the pinned Paseo and Porffor sources, verifies the checksums, installs `paseo-tp` with
`tp`, and checks the installed daemon, browser assets, and speech worker. On Linux these programs
must be static, and `tp` also installs `tpui`; its tests run and it must start. Another job packs
`tpui` as an AppImage, a Flatpak and a macOS disk image, starts each, and lets each update itself.
The `tpui_only` option of the manual trigger runs just that job. Pull requests that touch the native
build run the same checks. Use the manual trigger to verify a candidate; its
`compare_performance` option measures the installed release and npm Paseo on the same
runner with the same web assets, and saves JSON results and a job summary.

Push a tag matching the pinned Paseo version, such as `v0.22.4`, to publish. Add `-N` to
release the same Paseo version again, such as `v0.22.4-1`. `paseo --version` keeps the Paseo version.
After every platform passes verification, GitHub creates the release and attaches each file with its SHA-256 file. Only the publishing job has write access. Manage an existing release with the same tag explicitly.

The v0.20.0 build failed database startup. The SQLite binding passes standalone migration and persistent reopen through Paseo's database layer. Publication also requires the installed-daemon gate to pass.
