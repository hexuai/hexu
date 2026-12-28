# Porffor releases

The [Porffor release workflow](../.github/workflows/porffor-release.yml) applies the
compiler patches, builds an archive and installer for Linux x64, macOS arm64 and x64, and Windows
x64 from the pinned Paseo and Porffor sources, verifies the checksums, installs the archive with
`tp`, and checks the installed daemon, browser assets, and speech worker. The Linux archive also
contains `tpui`; its tests run and it must start. Pull requests that touch the native
build run the same checks. Use the manual trigger to verify a candidate; its
`compare_performance` option measures the installed archive and npm Paseo on the same
runner with the same web assets, and saves JSON results and a job summary.

Push a tag matching the pinned Paseo version, such as `v0.22.4`, to publish. Add `-N` to
release the same Paseo version again, such as `v0.22.4-1`. The archive name and
`paseo --version` keep the Paseo version.
GitHub creates the release only after verification succeeds on every platform and attaches each
archive and installer with its SHA-256 file. Only the publishing job has write
access. An existing release with the same tag must be managed explicitly.

The earlier v0.20.0 build failed database startup. The SQLite binding
passes a standalone migration and persistent reopen through Paseo's database
layer. The installed-daemon gate must also pass before publication.
