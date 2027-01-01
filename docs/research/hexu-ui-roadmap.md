# hexu-ui roadmap

Planned desktop and cross-platform interface improvements for `hexu-ui`.

## Text input spellcheck and autocorrect

- **Squiggly red underlines:** Underline misspelled prose words in composers and multi-line text inputs with a crisp red wavy underline using `Palette` danger/error tokens, without triggering false positives on fenced code blocks, inline backtick spans, URLs, file paths, `@mentions`, or `/slash` commands.
- **Right-click correction context menu:** Right-clicking a misspelled word opens a native-feeling context menu listing top spelling suggestions at the top (clicking a suggestion replaces the word in place while preserving undo history and caret/selection state), plus **Add to dictionary**, **Ignore**, and standard Cut/Copy/Paste actions.
- **Optional autocorrect & settings:** Provide a toggle in **Settings** for spellcheck and automatic typo correction, with user custom dictionary persisted atomically via `session::write_private` (`0600`).
- **Hot-path and cross-platform invariants:** Load dictionaries and compute suggestions off the UI thread (zero file I/O between keystroke and frame; stay within the 1 ms UI-thread frame budget), cache tokenized word checks by text revision, and work consistently across Linux (Wayland/X11), macOS, and Windows.

[Back to documentation](../README.md#architecture-and-research)
