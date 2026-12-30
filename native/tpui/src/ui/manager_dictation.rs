//! Centered Manager Dictation prompt overlay triggered by holding Cmd+Space (macOS) or
//! Alt+Space (Linux/Windows) from anywhere in the app.

use super::SpaceHold;
use super::composer::{DISC, LISTENING, dictation_disc, select_all, show_dictation_strip, take_send_key};
use crate::icons::Icon;
use crate::state::AppState;
use crate::theme::{ui_font, ui_row};
use crate::ui::widgets::{
    ButtonKind, CONTROL_HEIGHT, FieldStyle, TextButton, confirm_dialog, growing_field_with_id, text_field,
};
use egui::{Id, Key, Modifiers, Pos2, RichText, Role, Ui, WidgetInfo};
use fastframe_fonts::Weight;

/// Hold duration beyond which releasing the shortcut auto-finalizes and sends to Manager.
/// A quick tap shorter than this keeps the overlay open for typing or editing before Enter.
pub const HOLD_TO_SEND_THRESHOLD_SECS: f64 = 0.16;

/// Platform-appropriate shortcut label shown in tooltips, Settings, and the Onboarding Wizard.
pub const fn shortcut_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Cmd+Space"
    } else {
        "Alt+Space"
    }
}

/// Whether `modifiers` match the global Manager dictation shortcut for this platform
/// (`Cmd+Space` on macOS, `Alt+Space` on Linux and Windows).
pub const fn is_shortcut_modifiers(modifiers: Modifiers) -> bool {
    if cfg!(target_os = "macos") {
        modifiers.mac_cmd && !modifiers.ctrl && !modifiers.alt && !modifiers.shift
    } else {
        modifiers.alt && !modifiers.ctrl && !modifiers.mac_cmd && !modifiers.shift
    }
}

/// Persistent widget ID for the editable Manager dictation prompt field.
pub fn input_id() -> Id {
    Id::unique("manager_dictation_input")
}

/// Shows the "Ask Manager" prompt while it is open.
pub fn show(ctx: &egui::Context, state: &mut AppState) {
    if !state.manager.dictation.open {
        return;
    }
    let p = state.palette;
    let recording = state.dictation.is_recording();
    let partial = state.dictation.partial_text.trim().to_owned();
    let title = format!("Ask {}", state.manager_display_name());
    let has_text = !state.manager.dictation.text.trim().is_empty();
    let is_held = matches!(state.space_hold, Some(SpaceHold::ManagerHeld { .. }));
    let mut entered = false;
    let mut toggle_mic = false;
    let content = |ui: &mut Ui| {
        let listening = if is_held {
            format!("Listening. Release {} to send.", shortcut_label())
        } else {
            LISTENING.to_owned()
        };
        // Escape closes the whole prompt.
        show_dictation_strip(ui, state, &p, &listening, false);
        entered = take_send_key(ui, state.config.send_shortcut);
        let hint = format!("Message to {}", state.manager_display_name());
        let row = ui.available_rect_before_wrap();
        let mic_at = Pos2::new(row.right() - DISC * 0.5, row.top() + ui_row(CONTROL_HEIGHT) * 0.5);
        let width = row.width() - DISC - 4.0;
        let field = growing_field_with_id(ui, &p, input_id(), &mut state.manager.dictation.text, &hint, width);
        field.widget_info(|| WidgetInfo::labeled(Role::TextInput, ui.is_enabled(), hint.as_str()));
        if std::mem::take(&mut state.manager.dictation.focus_input) {
            field.request_focus();
        }
        toggle_mic = dictation_disc(ui, state, &p, mic_at, input_id());
    };
    let send = TextButton::new(ButtonKind::Primary, "Send")
        .icon(Icon::ArrowUp)
        .enabled(has_text || (recording && !partial.is_empty()));
    let answer = confirm_dialog(ctx, &p, "manager_dictation", 520.0, &title, content, send);

    if answer == Some(false) {
        state.cancel_manager_dictation(ctx);
    } else if toggle_mic {
        state.toggle_dictation(ctx);
    } else if entered && recording {
        state.finish_dictation(ctx);
    } else if answer == Some(true) || entered {
        if recording && !has_text {
            state.manager.dictation.auto_send_on_final = true;
            state.finish_dictation(ctx);
        } else {
            state.submit_manager_dictation(ctx);
        }
    } else {
        return;
    }
    ctx.request_repaint();
}

/// Asks for the name of the Manager while that dialog is open.
pub fn show_rename_dialog(ctx: &egui::Context, state: &mut AppState) {
    if !state.manager.rename_open {
        return;
    }
    let p = state.palette;
    let mut entered = false;
    let content = |ui: &mut Ui| {
        let detail = "The name in the sidebar, its tab and the voice prompt. Leave it empty for Manager.";
        ui.label(RichText::new(detail).font(ui_font(Weight::Regular, 13.0)).color(p.foreground_muted));
        ui.add_space(8.0);
        let width = ui.available_width();
        let draft = &mut state.manager.rename_draft;
        let field = text_field(ui, &p, "manager_name", draft, "Manager", width, FieldStyle::default());
        field.widget_info(|| WidgetInfo::labeled(Role::TextInput, ui.is_enabled(), "Manager name"));
        if std::mem::take(&mut state.manager.rename_focus) {
            field.request_focus();
            select_all(ui.ctx(), field.id, draft);
        }
        entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    };
    let save = TextButton::new(ButtonKind::Primary, "Save");
    let answer = confirm_dialog(ctx, &p, "manager_rename", 420.0, "Rename Manager", content, save);
    if entered || answer == Some(true) {
        let name = std::mem::take(&mut state.manager.rename_draft);
        state.set_manager_name(&name, true);
    }
    if entered || answer.is_some() {
        state.manager.rename_open = false;
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_modifiers_match_platform_and_reject_bare_space() {
        assert!(!is_shortcut_modifiers(Modifiers::NONE));
        assert!(!is_shortcut_modifiers(Modifiers::CTRL));
        assert!(!is_shortcut_modifiers(Modifiers::SHIFT));

        #[cfg(target_os = "macos")]
        {
            assert!(is_shortcut_modifiers(Modifiers::MAC_CMD));
            assert!(!is_shortcut_modifiers(Modifiers::ALT));
            assert_eq!(shortcut_label(), "Cmd+Space");
        }
        #[cfg(not(target_os = "macos"))]
        {
            assert!(is_shortcut_modifiers(Modifiers::ALT));
            assert!(!is_shortcut_modifiers(Modifiers::MAC_CMD));
            assert_eq!(shortcut_label(), "Alt+Space");
        }
    }
}
