# hexu-ui roadmap

Planned desktop and cross-platform interface improvements for `hexu-ui`.

## Text input spellcheck and autocorrect

- **Squiggly red underlines:** Underline misspelled prose words in composers and multi-line text inputs with a crisp red wavy underline using `Palette` danger/error tokens, without triggering false positives on fenced code blocks, inline backtick spans, URLs, file paths, `@mentions`, or `/slash` commands.
- **Right-click correction context menu:** Right-clicking a misspelled word opens a native-feeling context menu listing top spelling suggestions at the top (clicking a suggestion replaces the word in place while preserving undo history and caret/selection state), plus **Add to dictionary**, **Ignore**, and standard Cut/Copy/Paste actions.
- **Optional autocorrect & settings:** Provide a toggle in **Settings** for spellcheck and automatic typo correction, with user custom dictionary persisted atomically via `session::write_private` (`0600`).
- **Hot-path and cross-platform invariants:** Load dictionaries and compute suggestions off the UI thread (zero file I/O between keystroke and frame; stay within the 1 ms UI-thread frame budget), cache tokenized word checks by text revision, and work consistently across Linux (Wayland/X11), macOS, and Windows.

## Native hardware-accelerated WebRTC remote CUA streamer

- **Clean-room native transport in `cua-driver`:** Build a lightweight, permissively licensed (MIT/Apache, zero AGPL dependency) native hardware-encoded HEVC/H.264 WebRTC streamer inside `cua-driver` that plugs directly into the `hexu-ui` Desktop (`ActiveView::Cua`) tab alongside the optional external TailRemote viewer and the Paseo binary VNC fallback.
- **Full desktop platform coverage:** Reuse `cua-driver` capture and input pipelines across Linux (both X11 and Wayland), macOS, and Windows, eliminating the Wayland-only Linux gap for high-FPS remote hosts.
- **Low-latency P2P with automatic fallback:** Negotiate direct P2P WebRTC media (ICE/DTLS/SRTP) over LAN, Tailscale, or WireGuard when UDP is reachable, and fall back transparently to `cua-driver` binary VNC over the Paseo WebSocket when restricted to SSH, relay, or TCP-only links.
- **Virtual displays and lock-screen control:** Support headless virtual display creation, dynamic resolution matching to the `hexu-ui` Desktop tab viewport, and optional remote unlock workflows without requiring a separate third-party host installer.

[Back to documentation](../README.md#architecture-and-research)
