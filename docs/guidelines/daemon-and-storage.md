# Daemon, storage, and testing guidelines

Review rules for daemon safety, wire compatibility, reconnects, local storage, external links, and test isolation.

- **Port-6767 daemon:** never stop or restart without permission (hosts running agents). Run daemon tests on an isolated `PASEO_HOME` and port.
- **Mixed daemon versions:** gate versioned features on `state.features()`. New reply fields MUST be optional/defaulted; new tagged enums MUST carry `#[serde(other)]` (unparseable payloads can drop silently).
- **Client boundary:** UI reaches servers only via `UiCommand`/`DaemonEvent`; wire framing stays in `native/tpui/src/client/` ([backends.md](../reference/backends.md)).
- **Reconnects:** resend only daemon-deduplicated commands (messages by ID); other waiting commands MUST error on disconnect/drop.
- **Private storage:** write state atomically via `session::write_private` (`0600`, [session.rs](../../native/tpui/src/session.rs)); pre-create private SQLite files `0600`. Open daemon and other-agent DBs/transcripts read-only.
- **Store versions:** bump version on layout/semantics changes; rebuild other-version caches; leave newer non-cache data untouched.
- **External links:** open agent/plugin/page links only via `browser::open_link` or `browser::open_external_url` ([browser.rs](../../native/tpui/src/browser.rs), scheme-checked).
- **Test isolation:** under `cfg!(test)`, disable or isolate settings/state/cache writes and sound to temp paths. Tests missing required tools/files/env MUST fail or print not-run.
- **Platform reporting:** CI runs full `tpui` tests on Linux only (subset Windows, GPU sampler macOS); report unrun platforms untested. Run `cargo test --locked` in `native/tpui/mobile/` after editing `protocol.rs` or `turbopaseo.rs`.
