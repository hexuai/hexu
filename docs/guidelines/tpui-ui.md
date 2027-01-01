# TPUI interface guidelines

Review rules for widgets, accessibility, colors, confirmations, error recovery, and motion in `native/tpui`.

- **Widgets & accessibility:** prefer [widgets.rs](../../native/tpui/src/ui/widgets.rs). Hand-painted controls MUST set role, name, and state via `widget_info` and render keyboard focus + hover (required by screen readers, keyboard nav, and the [interaction benchmark](../performance/performance.md#ui-interaction-benchmark)).
- **Colors & status:** use `Palette` tokens, never literals (except art, brand marks, charts). Color-coded status MUST also convey meaning via text, icon, or spoken name (for High Contrast, E-ink, Zen grayscale, and color blindness).
- **Confirmations:** confirm stops/deletes via [loss.rs](../../native/tpui/src/loss.rs), `confirm_removal`, or `confirm_dialog`. The 2nd click of a double-click MUST NOT confirm.
- **Optimistic failure:** revert optimistic UI, display the error, and restore typed text.
- **Motion:** stop decorative motion when **Settings → Motion** is off (`motion::is_on()` in [motion.rs](../../native/tpui/src/motion.rs)). Timing/repaint rules: [tpui-performance.md](tpui-performance.md#motion-and-repaint-discipline).
