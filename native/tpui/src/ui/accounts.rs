//! The menu of a subscription account, and the dialog that signs one in, names it, removes it or
//! uses a banked reset.

use crate::accounts::{AccountDialog, AccountTask, LONGEST_NAME, SIGN_IN_FAMILIES};
use crate::display::{clock_time, provider_label};
use crate::icons::{BrandIcon, Icon};
use crate::plugins::{LoginView, SubscriptionAccount, UsageResets};
use crate::state::AppState;
use crate::theme::{Palette, ui_font};
use crate::ui::plugins::time_until;
use crate::ui::widgets::{
    ButtonKind, FieldStyle, IconButton, MenuRow, TextButton, confirm_dialog, copy_button, menu_row, muted, text_field,
};
use egui::{Label, RichText, Ui};
use fastframe_fonts::Weight;
use std::time::Instant;

const WIDTH: f32 = 460.0;

/// What the menu of `account` offers beside its buttons.
fn menu_tasks(account: &SubscriptionAccount) -> Vec<(AccountTask, Icon, &'static str)> {
    let mut tasks = Vec::new();
    if account.can_sign_in() {
        tasks.push((AccountTask::SignIn, Icon::LogIn, "Sign in again"));
    }
    if account.usable_reset().is_some() {
        tasks.push((AccountTask::Redeem, Icon::RefreshCw, "Use a banked reset"));
    }
    tasks.push((AccountTask::Rename, Icon::Pencil, "Rename"));
    if account.kind != "main" {
        tasks.push((AccountTask::Remove, Icon::Trash, "Remove"));
    }
    tasks
}

pub fn account_menu(ui: &mut Ui, p: &Palette, account: &SubscriptionAccount) -> Option<AccountTask> {
    let tip = format!("More actions for {}", account.label);
    let button = IconButton::new(Icon::Ellipsis, &tip).show(ui, p);
    let mut picked = None;
    egui::Popup::menu(&button).gap(4.0).align(egui::RectAlign::BOTTOM_END).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (task, icon, label) in menu_tasks(account) {
            let danger = task == AccountTask::Remove;
            if menu_row(ui, p, MenuRow { icon: Some(icon), label, danger, ..Default::default() }).clicked() {
                picked = Some(task);
            }
        }
    });
    picked
}

/// How many resets the account can use, and until when.
pub fn resets_line(resets: &UsageResets) -> String {
    let mut line = match resets.available {
        1 => "1 banked reset".to_owned(),
        count => format!("{count} banked resets"),
    };
    if let Some(left) = resets.expires_at.as_deref().and_then(time_until) {
        line.push_str(&format!(", use within {left}"));
    }
    if let Some(reason) = resets.blocked_reason.as_deref().filter(|_| !resets.usable_now) {
        line.push_str(&format!(" · {reason}"));
    }
    line
}

/// Where the user signs in, and whether the page gives a code to paste here.
fn sign_in_link(login: &LoginView) -> (Option<&str>, bool) {
    let (url, code_url) = (login.url.as_deref(), login.code_url.as_deref());
    let pastes = matches!(login.family.as_str(), "claude" | "antigravity")
        && (login.method == "code" || url.is_none())
        && code_url.is_some();
    (if pastes { code_url } else { url.or(code_url) }, pastes)
}

fn wrapped(ui: &mut Ui, text: RichText) {
    ui.add(Label::new(text).wrap());
}

/// The text field of the dialog. Returns whether Enter was pressed in it.
fn dialog_field(ui: &mut Ui, p: &Palette, text: &mut String, name: &str) -> bool {
    let field = text_field(ui, p, ("account_dialog", name), text, name, ui.available_width(), FieldStyle::default());
    ui.ctx().accesskit_node_builder(field.id, |node| node.set_label(name));
    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    if enter || ui.memory(|m| m.focused().is_none()) {
        field.request_focus();
    }
    enter
}

/// Returns whether Enter was pressed in the field for the code.
fn sign_in_steps(ui: &mut Ui, p: &Palette, login: &LoginView, code: &mut String) -> bool {
    let service = provider_label(&login.family);
    let (link, pastes) = sign_in_link(login);
    let step = |text: String| RichText::new(text).font(ui_font(Weight::Medium, 13.0)).color(p.foreground);
    wrapped(ui, step(format!("1. Open the {service} sign-in page")));
    if let Some(link) = link {
        ui.horizontal(|ui| {
            copy_button(ui, p, "Copy the link", link);
            ui.add(Label::new(muted(p, link)).truncate());
        });
        wrapped(ui, muted(p, "Your browser stays signed in to this account. Open the link in a private window to avoid that."));
    }
    ui.add_space(8.0);
    if let Some(user_code) = &login.user_code {
        wrapped(ui, step(if login.family == "muse" { "2. Check that the page shows this code" } else { "2. Enter this code on that page" }.to_owned()));
        ui.horizontal(|ui| {
            copy_button(ui, p, "Copy the code", user_code);
            ui.add(Label::new(RichText::new(user_code).font(crate::theme::ui_mono(16.0)).color(p.foreground)).selectable(true));
        });
    }
    if pastes {
        wrapped(ui, step("2. Paste the code shown after you sign in".to_owned()));
        return dialog_field(ui, p, code, "Sign-in code");
    }
    ui.add_space(4.0);
    wrapped(ui, muted(p, "This closes by itself once you have signed in."));
    false
}

/// What the dialog asks, its button, and whether it can be pressed.
fn question(dialog: &AccountDialog) -> (String, ButtonKind, &'static str, bool) {
    let is_named = !dialog.text.trim().is_empty();
    match dialog.task {
        AccountTask::Rename => {
            let fits = dialog.text.trim().encode_utf16().count() <= LONGEST_NAME;
            let changed = dialog.text.trim() != dialog.label;
            ("Rename account".to_owned(), ButtonKind::Primary, "Rename", is_named && fits && changed)
        }
        AccountTask::Remove => (format!("Remove “{}”?", dialog.label), ButtonKind::Danger, "Remove", true),
        AccountTask::Redeem => (format!("Use a banked reset on “{}”?", dialog.label), ButtonKind::Primary, "Use reset", true),
        AccountTask::SignIn => {
            let title = match &dialog.account_id {
                Some(_) => format!("Sign in to “{}”", dialog.label),
                None => format!("Add a {} account", provider_label(&dialog.family)),
            };
            let (label, is_ready) = match &dialog.login {
                Some(login) if login.step == "waiting" => {
                    let (link, pastes) = sign_in_link(login);
                    if pastes && is_named { ("Continue", true) } else { ("Open sign-in page", link.is_some()) }
                }
                Some(login) if login.is_open() => ("Continue", false),
                _ => ("Try again", !dialog.busy),
            };
            (title, ButtonKind::Primary, label, is_ready)
        }
    }
}

pub fn show_account_dialog(ctx: &egui::Context, state: &mut AppState) {
    if let Some(wait) = state.poll_sign_in(Instant::now()) {
        ctx.request_repaint_after(wait);
    }
    let Some(mut dialog) = state.account_dialog.take() else { return };
    let p = state.palette;
    let account = state.subscriptions.accounts.iter().find(|account| Some(&account.id) == dialog.account_id.as_ref());
    let (title, kind, label, is_ready) = question(&dialog);
    let waits = dialog.busy || dialog.login.as_ref().is_some_and(|login| login.is_open() && login.step != "waiting");
    let confirm = TextButton::new(kind, label).enabled(is_ready && !waits);
    let confirm = if waits { confirm.busy() } else { confirm };
    let mut other_method = None;
    let mut enter = false;
    let content = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        match dialog.task {
            AccountTask::Rename => {
                enter |= dialog_field(ui, &p, &mut dialog.text, "Account name");
                if dialog.text.trim().encode_utf16().count() > LONGEST_NAME {
                    wrapped(ui, RichText::new(format!("At most {LONGEST_NAME} characters")).color(p.status_danger));
                }
            }
            AccountTask::Remove => {
                let moves = matches!(dialog.family.as_str(), "claude" | "pi");
                wrapped(ui, muted(&p, "The plugin signs the account out on the daemon’s computer and keeps its folder for 7 days. An account whose folder the plugin did not make only leaves the list."));
                wrapped(ui, muted(&p, if moves {
                    "Agents on it move to the default account and keep their conversations."
                } else {
                    "Conversations on it cannot move. The plugin refuses to remove it until they are archived."
                }));
            }
            AccountTask::Redeem => {
                if let Some(resets) = account.and_then(SubscriptionAccount::usable_reset) {
                    wrapped(ui, muted(&p, resets_line(resets)));
                    if !resets.refills.is_empty() {
                        wrapped(ui, muted(&p, format!("It refills: {}.", resets.refills.join(", "))));
                    }
                }
                wrapped(ui, RichText::new("A used reset cannot be undone.").color(p.foreground));
            }
            AccountTask::SignIn => match &dialog.login {
                Some(login) if login.step == "waiting" => {
                    let login = login.clone();
                    enter |= sign_in_steps(ui, &p, &login, &mut dialog.text) && label == "Continue";
                    if let Some(message) = &login.message {
                        wrapped(ui, muted(&p, message));
                    }
                    let has_both = login.family != "claude" || login.url.is_some() && login.code_url.is_some();
                    let has_browser = state.subscriptions.browser_sign_in && state.sees_processes();
                    if has_browser && has_both && !matches!(login.family.as_str(), "antigravity" | "muse") && !dialog.busy {
                        let (method, label) = match login.method.as_str() {
                            "code" => ("browser", "Use the browser on this computer"),
                            _ => ("code", "Use a code from another device"),
                        };
                        if TextButton::new(ButtonKind::Ghost, label).show(ui, &p).clicked() {
                            other_method = Some(method);
                        }
                    }
                }
                Some(login) if login.is_open() => wrapped(ui, muted(&p, if login.step == "verifying" { "Checking the account" } else { "Preparing the sign-in" })),
                Some(login) => wrapped(ui, RichText::new(login.message.as_deref().unwrap_or("The sign-in did not finish.")).color(p.status_danger)),
                None if dialog.busy => wrapped(ui, muted(&p, "Preparing the sign-in")),
                None => {}
            },
        }
        if let Some(error) = &dialog.error {
            wrapped(ui, RichText::new(error).color(p.status_danger));
        }
    };
    let answer = confirm_dialog(ctx, &p, "account_dialog", WIDTH, &title, content, confirm);
    let answer = answer.or(enter.then_some(true));
    let method = dialog.login.as_ref().map_or_else(|| "code".to_owned(), |login| login.method.clone());
    let link = dialog.login.as_ref().filter(|login| login.step == "waiting").and_then(|login| sign_in_link(login).0.map(str::to_owned));
    state.account_dialog = Some(dialog);
    match (answer, other_method) {
        (Some(false), _) => state.close_account_dialog(),
        (Some(true), _) if waits || !is_ready => {}
        (Some(true), _) => match label {
            "Open sign-in page" => {
                if let Some(Err(error)) = link.map(|link| crate::browser::open_external_url(&link)) {
                    state.show_toast(format!("Could not open the page: {error}"));
                }
            }
            "Try again" => state.start_sign_in(&method),
            _ => state.confirm_account_dialog(),
        },
        (None, Some(method)) => state.start_sign_in(method),
        (None, None) => return,
    }
    state.changes.everything();
    ctx.request_repaint();
}

/// The button that adds an account, with a menu of the providers that sign in here.
pub fn add_button(ui: &mut Ui, p: &Palette) -> Option<&'static str> {
    let button = TextButton::new(ButtonKind::Primary, "Add account").icon(Icon::Plus).show(ui, p);
    let mut picked = None;
    egui::Popup::menu(&button).gap(4.0).align(egui::RectAlign::BOTTOM_END).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for family in SIGN_IN_FAMILIES {
            let label = provider_label(family);
            let (icon, brand) = (Some(Icon::for_provider(family)), BrandIcon::for_provider(family));
            if menu_row(ui, p, MenuRow { icon, brand, label: &label, ..Default::default() }).clicked() {
                picked = Some(family);
            }
        }
    });
    picked
}

/// Why the usage is missing or old.
pub fn usage_note(account: &SubscriptionAccount) -> Option<String> {
    let usage = account.usage.as_ref()?;
    let reason = usage.error.as_deref().filter(|reason| !reason.is_empty())?;
    Some(if usage.windows.is_empty() || usage.fetched_at.is_empty() {
        format!("Usage could not be read: {reason}")
    } else {
        format!("Usage is from {}. The last try failed: {reason}", clock_time(&usage.fetched_at))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::ConnectionState;
    use egui::{Event, Key, Modifiers};
    use serde_json::json;

    fn page() -> (egui::Context, AppState) {
        let (ctx, mut state) = crate::ui::tests::test_ctx_and_state();
        state.connection = ConnectionState::Connected(Default::default());
        state.subscriptions.accounts = serde_json::from_value(json!([{ "id": "work", "family": "claude", "label": "Work", "kind": "added",
            "usage": { "resets": { "available": 1, "usableNow": true, "refills": ["Weekly"] } } }])).unwrap();
        (ctx, state)
    }

    fn open(state: &mut AppState, task: AccountTask) {
        let account = state.subscriptions.accounts[0].clone();
        state.open_account_dialog(task, "claude".into(), Some(&account));
    }

    fn press(ctx: &egui::Context, state: &mut AppState, key: Option<Key>) {
        let event = |key| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        let input = egui::RawInput { events: key.map(event).into_iter().collect(), focused: true, ..Default::default() };
        ctx.run_ui(input, |ui| show_account_dialog(ui.ctx(), state)).drop_without_applying_deltas();
    }

    #[test]
    fn enter_renames_but_never_removes_or_uses_a_reset() {
        for (task, is_sent) in [(AccountTask::Rename, true), (AccountTask::Remove, false), (AccountTask::Redeem, false)] {
            let (ctx, mut state) = page();
            open(&mut state, task);
            (0..3).for_each(|_| press(&ctx, &mut state, None));
            state.account_dialog.as_mut().unwrap().text = "Office".into();
            press(&ctx, &mut state, Some(Key::Enter));
            assert_eq!(state.account_dialog.as_ref().unwrap().busy, is_sent, "{task:?}");
            press(&ctx, &mut state, Some(Key::Escape));
            assert!(state.account_dialog.is_none());
        }
    }

    #[test]
    fn an_unchanged_name_leaves_the_button_dimmed() {
        let (ctx, mut state) = page();
        ctx.enable_accesskit();
        open(&mut state, AccountTask::Rename);
        for (name, is_dimmed) in [("Work", true), ("Office", false), ("", true)] {
            state.account_dialog.as_mut().unwrap().text = name.into();
            press(&ctx, &mut state, None);
            let mut output = ctx.run_ui(Default::default(), |ui| show_account_dialog(ui.ctx(), &mut state));
            let update = output.platform_output.accesskit_update.take().unwrap();
            output.drop_without_applying_deltas();
            let mut buttons = update.nodes.iter().filter(|(_, node)| node.label() == Some("Rename"));
            let (_, button) = buttons.next().expect("a button");
            assert_eq!(button.is_disabled(), is_dimmed, "{name:?}");
        }
    }

    #[test]
    fn the_menu_offers_only_what_the_account_can_do() {
        let (_, state) = page();
        let mut account = state.subscriptions.accounts[0].clone();
        let tasks = |account: &SubscriptionAccount| menu_tasks(account).iter().map(|(task, ..)| *task).collect::<Vec<_>>();
        assert_eq!(tasks(&account), [AccountTask::SignIn, AccountTask::Redeem, AccountTask::Rename, AccountTask::Remove]);
        account.kind = "main".into();
        account.auth = "api".into();
        account.usage.as_mut().unwrap().resets.as_mut().unwrap().usable_now = false;
        assert_eq!(tasks(&account), [AccountTask::Rename]);
    }

    #[test]
    fn the_link_and_the_code_follow_the_provider() {
        let login = |family: &str, method: &str, url: Option<&str>, code_url: Option<&str>| LoginView {
            family: family.into(), method: method.into(), url: url.map(Into::into), code_url: code_url.map(Into::into), ..Default::default()
        };
        assert_eq!(sign_in_link(&login("claude", "code", Some("a"), Some("b"))), (Some("b"), true));
        assert_eq!(sign_in_link(&login("claude", "browser", Some("a"), Some("b"))), (Some("a"), false));
        assert_eq!(sign_in_link(&login("claude", "browser", None, Some("b"))), (Some("b"), true));
        assert_eq!(sign_in_link(&login("codex", "code", Some("a"), None)), (Some("a"), false));
    }
}
