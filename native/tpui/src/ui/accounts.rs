//! Actions and confirmation dialogs for subscription accounts.

mod editor;

use crate::accounts::{AccountDialog, AccountTask, Editor, LONGEST_NAME, SIGN_IN_FAMILIES};
use crate::display::{clock_time, provider_label};
use crate::icons::{BrandIcon, Icon};
use crate::plugins::{LoginView, SubscriptionAccount, UsageResets};
use crate::state::AppState;
use crate::theme::{Palette, ui_font};
use crate::ui::plugins::time_until;
use crate::ui::widgets::{
    ButtonKind, FieldStyle, IconButton, MenuRow, TextButton, checkbox, confirm_removal, copy_button,
    dialog_with_actions, menu_row, muted, text_field,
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
    let mut edit = |kind: Editor, icon| tasks.push((AccountTask::Edit(kind), icon, kind.title()));
    if account.proxy_editable {
        edit(Editor::Proxy, Icon::Globe);
    }
    if account.sessions_shared.is_some() {
        edit(Editor::Sessions, Icon::Folder);
    }
    if account.bedrock.is_some() {
        edit(Editor::Bedrock, Icon::Cloud);
    } else if account.vertex.is_some() {
        edit(Editor::Vertex, Icon::Cloud);
    } else if account.azure.is_some() {
        edit(Editor::Azure, Icon::Cloud);
    } else if account.is_api() || account.api_editable {
        edit(Editor::Api, Icon::KeyRound);
    }
    if !account.is_api() && account.family != "pi" {
        edit(Editor::Priority, Icon::ListOrdered);
        if account.usage.as_ref().is_some_and(|u| !u.windows.is_empty()) {
            edit(Editor::Ceiling, Icon::Gauge);
        }
        if account.family == "codex" {
            edit(Editor::Fast, Icon::Sparkles);
        }
    }
    edit(Editor::Plan, Icon::CalendarDays);
    edit(Editor::Details, Icon::Info);
    tasks.push((AccountTask::Rename, Icon::Pencil, "Rename"));
    if account.kind != "main" {
        tasks.push((AccountTask::Remove, Icon::Trash, "Remove"));
    }
    tasks
}

pub(super) fn account_menu(
    ui: &mut Ui,
    p: &Palette,
    account: &SubscriptionAccount,
    tight: bool,
) -> Option<super::plugins::AccountAction> {
    use super::plugins::AccountAction;
    let tip = format!("More actions for {}", account.label);
    let button = IconButton::new(Icon::Ellipsis, &tip).show(ui, p);
    let mut picked = None;
    egui::Popup::menu(&button).gap(4.0).align(egui::RectAlign::BOTTOM_END).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if tight {
            for (label, task) in super::plugins::account_actions(account) {
                if !matches!(task, AccountAction::Ask(_))
                    && menu_row(ui, p, MenuRow { label, ..Default::default() }).clicked()
                {
                    picked = Some(task);
                }
            }
            if !account.is_api()
                && menu_row(
                    ui,
                    p,
                    MenuRow { label: "Refresh usage", icon: Some(Icon::RefreshCw), ..Default::default() },
                )
                .clicked()
            {
                picked = Some(AccountAction::Refresh);
            }
        }
        for (task, icon, label) in menu_tasks(account) {
            let danger = task == AccountTask::Remove;
            if menu_row(ui, p, MenuRow { icon: Some(icon), label, danger, ..Default::default() }).clicked() {
                picked = Some(AccountAction::Ask(task));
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
            ui.label(muted(p, "Copy the link to use another browser."));
        });
        wrapped(
            ui,
            muted(p, "Your browser stays signed in to this account. Open the link in a private window to avoid that."),
        );
    }
    ui.add_space(8.0);
    if let Some(user_code) = &login.user_code {
        wrapped(
            ui,
            step(
                if login.family == "muse" {
                    "2. Check that the page shows this code"
                } else {
                    "2. Enter this code on that page"
                }
                .to_owned(),
            ),
        );
        ui.horizontal(|ui| {
            copy_button(ui, p, "Copy the code", user_code);
            ui.add(
                Label::new(RichText::new(user_code).font(crate::theme::ui_mono(16.0)).color(p.foreground))
                    .selectable(true),
            );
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
    if dialog.preload().is_some() && !dialog.form.loaded && dialog.error.is_some() {
        return ("Could not load account details".into(), ButtonKind::Primary, "Retry", true);
    }
    match dialog.task {
        AccountTask::Edit(kind) => {
            let (button, ready) = match kind {
                Editor::Add | Editor::Details => ("Close", true),
                Editor::Activity => ("Refresh", true),
                Editor::Preview => ("Preview", true),
                Editor::Proxy => {
                    let typed = dialog.form.values["proxy"].as_str().unwrap_or("").trim();
                    if dialog.form.choice == "clear" {
                        ("Remove proxy", true)
                    } else {
                        ("Save", !typed.is_empty() && !typed.contains("•••"))
                    }
                }
                Editor::Backups => ("Restore", !dialog.form.choice.is_empty()),
                Editor::Family => ("Apply", !dialog.form.choice.is_empty()),
                Editor::Ceiling => ("Save", dialog.form.values["windowId"].is_string()),
                Editor::Fork => ("Continue", true),
                Editor::Import => ("Import", true),
                _ => ("Save", true),
            };
            let target =
                if dialog.label.is_empty() { provider_label(&dialog.family).to_string() } else { dialog.label.clone() };
            let title = if dialog.family.is_empty() {
                kind.title().to_string()
            } else {
                format!("{} · {target}", kind.title())
            };
            (title, if kind == Editor::Backups { ButtonKind::Danger } else { ButtonKind::Primary }, button, ready)
        }
        AccountTask::Rename => {
            let fits = dialog.text.trim().encode_utf16().count() <= LONGEST_NAME;
            let changed = dialog.text.trim() != dialog.label;
            ("Rename account".to_owned(), ButtonKind::Primary, "Rename", is_named && fits && changed)
        }
        AccountTask::Remove => (
            format!("Remove “{}”?", dialog.label),
            ButtonKind::Danger,
            "Remove",
            dialog.form.result["conversations"].as_array().is_none_or(Vec::is_empty) || dialog.form.archive,
        ),
        AccountTask::Redeem => {
            (format!("Use a banked reset on “{}”?", dialog.label), ButtonKind::Primary, "Use reset", true)
        }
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
    if let Some(opening) = &dialog.opening {
        match opening.try_recv() {
            Ok(true) => dialog.opening = None,
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            _ => {
                dialog.opening = None;
                dialog.error = Some("We couldn’t open a browser. Copy the link and open it yourself.".into());
            }
        }
    }
    let p = state.palette;
    let account = state.subscriptions.accounts.iter().find(|account| Some(&account.id) == dialog.account_id.as_ref());
    let (title, kind, label, is_ready) = question(&dialog);
    let waits = dialog.busy || dialog.login.as_ref().is_some_and(|login| login.is_open() && login.step != "waiting");
    let confirm = TextButton::new(kind, label).enabled(is_ready && !waits);
    let confirm = if waits { confirm.busy() } else { confirm };
    let mut other_method = None;
    let mut enter = false;
    let mut step = None;
    let removal = dialog.task == AccountTask::Remove && label != "Retry";
    let read = dialog.preload();
    let scroll = matches!(dialog.task, AccountTask::Edit(_) | AccountTask::Remove | AccountTask::SignIn);
    let content = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        let mut draw = |ui: &mut Ui| {
            if read.is_some() && !dialog.form.loaded {
                if dialog.busy {
                    wrapped(ui, muted(&p, "Loading…"));
                }
            } else {
                match dialog.task {
                    AccountTask::Edit(kind) => {
                        ui.add_enabled_ui(!waits, |ui| {
                            step = editor::editor(ui, &p, &mut dialog, kind, &state.subscriptions, account)
                        });
                    }
                    AccountTask::Rename => {
                        enter |= dialog_field(ui, &p, &mut dialog.text, "Account name");
                        if dialog.text.trim().encode_utf16().count() > LONGEST_NAME {
                            wrapped(
                                ui,
                                RichText::new(format!("At most {LONGEST_NAME} characters")).color(p.status_danger),
                            );
                        }
                    }
                    AccountTask::Remove => {
                        if let Some(a) = account {
                            if a.external_home {
                                wrapped(
                                    ui,
                                    muted(
                                        &p,
                                        "The account leaves the registry. Its folder and files stay on the host.",
                                    ),
                                );
                                if !a.is_api() && a.family != "pi" {
                                    checkbox(ui, &p, &mut dialog.form.sign_out, "Also sign out on the host");
                                }
                            } else {
                                wrapped(
                                    ui,
                                    muted(
                                        &p,
                                        if a.is_api() {
                                            "The plugin keeps the folder and saved credentials in trash for 7 days. External service account files stay in place."
                                        } else {
                                            "The plugin signs out on the host and deletes the account folder after 7 days."
                                        },
                                    ),
                                );
                            }
                        }
                        if let Some(held) = dialog.form.result["conversations"].as_array().filter(|v| !v.is_empty()) {
                            wrapped(ui, muted(&p, "These conversations cannot move to another account."));
                            for item in held {
                                wrapped(
                                    ui,
                                    muted(
                                        &p,
                                        item["title"].as_str().or(item["agentId"].as_str()).unwrap_or("Conversation"),
                                    ),
                                );
                            }
                            checkbox(ui, &p, &mut dialog.form.archive, "Archive these conversations before removal");
                        } else {
                            wrapped(
                                ui,
                                muted(&p, "New agents use the default account. Portable conversations move with them."),
                            );
                        }
                    }
                    AccountTask::Redeem => {
                        if let Some(resets) = account.and_then(SubscriptionAccount::usable_reset) {
                            wrapped(ui, muted(&p, resets_line(resets)));
                            if !resets.refills.is_empty() {
                                wrapped(ui, muted(&p, format!("Refills {}.", resets.refills.join(", "))));
                            }
                        }
                        wrapped(ui, RichText::new("A used reset cannot be undone.").color(p.foreground));
                    }
                    AccountTask::SignIn => match &dialog.login {
                        Some(login) if login.step == "waiting" => {
                            let login = login.clone();
                            enter |= sign_in_steps(ui, &p, &login, &mut dialog.text) && label == "Continue";
                            let has_both = login.family != "claude" || login.url.is_some() && login.code_url.is_some();
                            let has_browser = state.subscriptions.browser_sign_in && state.sees_processes();
                            if has_browser
                                && has_both
                                && !matches!(login.family.as_str(), "antigravity" | "muse")
                                && !dialog.busy
                            {
                                let (method, label) = match login.method.as_str() {
                                    "code" => ("browser", "Use the browser on this computer"),
                                    _ => ("code", "Use a code from another device"),
                                };
                                if TextButton::new(ButtonKind::Ghost, label).show(ui, &p).clicked() {
                                    other_method = Some(method);
                                }
                            }
                        }
                        Some(login) if login.is_open() => wrapped(
                            ui,
                            muted(
                                &p,
                                if login.step == "verifying" {
                                    "Checking the account"
                                } else {
                                    "Preparing the sign-in"
                                },
                            ),
                        ),
                        Some(_) => wrapped(
                            ui,
                            RichText::new("Sign-in didn’t finish. Try again or cancel to skip.")
                                .color(p.status_danger),
                        ),
                        None if dialog.busy => wrapped(ui, muted(&p, "Preparing the sign-in")),
                        None => {}
                    },
                }
            }
            if let Some(error) = &dialog.error {
                wrapped(ui, RichText::new(error).color(p.status_danger));
            }
        };
        if scroll {
            egui::ScrollArea::vertical().max_height((ctx.viewport_rect().height() - 180.0).max(100.0)).show(ui, draw);
        } else {
            draw(ui);
        }
    };
    let answer =
        dialog_with_actions(ctx, &p, "account_dialog", if scroll { 540.0 } else { WIDTH }, &title, content, |ui| {
            if removal && !waits {
                if is_ready {
                    return confirm_removal(ui, &p, "Remove");
                }
                TextButton::new(ButtonKind::Danger, "Remove").enabled(false).show(ui, &p);
                return TextButton::new(ButtonKind::Secondary, "Keep").show(ui, &p).clicked().then_some(false);
            }
            let response = ui.add_enabled_ui(is_ready || waits, |ui| confirm.show(ui, &p)).inner;
            let accepted = response.clicked() && !response.double_clicked();
            let canceled = label != "Close" && TextButton::new(ButtonKind::Secondary, "Cancel").show(ui, &p).clicked();
            (accepted || canceled).then_some(accepted)
        });
    let answer = answer.or(enter.then_some(true));
    let method = dialog.login.as_ref().map_or_else(|| "code".to_owned(), |login| login.method.clone());
    let link = dialog
        .login
        .as_ref()
        .filter(|login| login.step == "waiting")
        .and_then(|login| sign_in_link(login).0.map(str::to_owned));
    if let Some(step) = step {
        match step {
            editor::Step::Open(task, scope) => {
                let options = if task != AccountTask::SignIn {
                    serde_json::Value::Null
                } else if let Some(scope) = scope {
                    serde_json::json!({"scope":scope})
                } else {
                    dialog.form.values
                };
                let account = account.cloned();
                state.open_account_form(task, dialog.family, account.as_ref(), options);
            }
            editor::Step::Query(method, input) => {
                state.account_dialog = Some(dialog);
                state.submit_account_request(method, input);
            }
        }
        state.changes.everything();
        ctx.request_repaint();
        return;
    }
    state.account_dialog = Some(dialog);
    match (answer, other_method) {
        (Some(false), _) => state.close_account_dialog(),
        (Some(true), _) if waits || !is_ready => {}
        (Some(true), _) => match label {
            "Close" => state.close_account_dialog(),
            "Retry" | "Refresh" => {
                if let Some((method, input)) = read {
                    state.submit_account_request(method, input);
                }
            }
            "Open sign-in page" => {
                if !cfg!(test) && let (Some(link), Some(dialog)) = (link, &mut state.account_dialog) {
                    let (send, recv) = std::sync::mpsc::channel();
                    dialog.opening = Some(recv);
                    dialog.error = None;
                    let ctx = ctx.clone();
                    let _ = std::thread::Builder::new().name("tpui-login-page".into()).spawn(move || {
                        let _ = send.send(crate::browser::open_external_url(&link).is_ok());
                        ctx.request_repaint();
                    });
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
        for family in SIGN_IN_FAMILIES.into_iter().chain(["pi"]) {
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
        state.subscriptions.accounts =
            serde_json::from_value(json!([{ "id": "work", "family": "claude", "label": "Work", "kind": "added",
            "usage": { "resets": { "available": 1, "usableNow": true, "refills": ["Weekly"] } } }]))
            .unwrap();
        (ctx, state)
    }

    fn open(state: &mut AppState, task: AccountTask) {
        let account = state.subscriptions.accounts[0].clone();
        state.open_account_dialog(task, "claude".into(), Some(&account));
    }

    fn press(ctx: &egui::Context, state: &mut AppState, key: Option<Key>) {
        let event =
            |key| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        let input =
            egui::RawInput { events: key.map(event).into_iter().collect(), focused: true, ..Default::default() };
        ctx.run_ui(input, |ui| show_account_dialog(ui.ctx(), state)).drop_without_applying_deltas();
    }

    #[test]
    fn enter_renames_but_never_removes_or_uses_a_reset() {
        for (task, is_sent) in [(AccountTask::Rename, true), (AccountTask::Remove, false), (AccountTask::Redeem, false)]
        {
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
    fn the_picker_clears_only_elapsed_windows_and_ignores_signed_out_readings() {
        let mut account: SubscriptionAccount = serde_json::from_value(json!({
            "status":"ready","usage":{"windows":[
                {"label":"5-hour","id":"primary","usedPercent":99,"resetsAt":"2000-01-01T00:00:00Z"},
                {"label":"Weekly","id":"secondary","usedPercent":35}
            ]}
        }))
        .unwrap();
        assert_eq!(crate::ui::composer::current_usage(&account), Some(35.0));
        let text = crate::ui::composer::account_detail(&account);
        assert!(text.contains("5-hour 100% left"));
        assert!(text.contains("Weekly 65% left"));
        assert_eq!(crate::ui::composer::picker_summary(&account).as_deref(), Some("5h 100% left · 7d 65% left"));
        account.status = "signed_out".into();
        assert_eq!(crate::ui::composer::current_usage(&account), None);
    }

    #[test]
    fn provider_forms_render_without_credentials_and_escape_cancels() {
        for (kind, family) in [
            (Editor::Add, "claude"),
            (Editor::Api, "claude"),
            (Editor::Azure, "codex"),
            (Editor::Vertex, "pi"),
            (Editor::Bedrock, "claude"),
            (Editor::Preferences, ""),
            (Editor::Backups, ""),
            (Editor::Family, "claude"),
            (Editor::Order, "claude"),
        ] {
            let (ctx, mut state) = page();
            state.open_account_dialog(AccountTask::Edit(kind), family.into(), None);
            if let Some((method, _)) = state.account_dialog.as_ref().unwrap().preload() {
                state.account_answered(method, Ok(&json!({"values":{},"revision":"r","backups":[]})));
            }
            for _ in 0..3 {
                press(&ctx, &mut state, None);
            }
            assert!(!state.account_dialog.as_ref().unwrap().busy, "{kind:?}");
            press(&ctx, &mut state, Some(Key::Escape));
            assert!(state.account_dialog.is_none(), "{kind:?}");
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
        let tasks =
            |account: &SubscriptionAccount| menu_tasks(account).iter().map(|(task, ..)| *task).collect::<Vec<_>>();
        assert_eq!(
            tasks(&account),
            [
                AccountTask::SignIn,
                AccountTask::Redeem,
                AccountTask::Edit(Editor::Priority),
                AccountTask::Edit(Editor::Plan),
                AccountTask::Edit(Editor::Details),
                AccountTask::Rename,
                AccountTask::Remove
            ]
        );
        account.kind = "main".into();
        account.auth = "api".into();
        account.usage.as_mut().unwrap().resets.as_mut().unwrap().usable_now = false;
        assert_eq!(
            tasks(&account),
            [
                AccountTask::Edit(Editor::Api),
                AccountTask::Edit(Editor::Plan),
                AccountTask::Edit(Editor::Details),
                AccountTask::Rename
            ]
        );
    }

    #[test]
    fn editing_a_proxy_never_resubmits_the_masked_password() {
        let (_, mut state) = page();
        let a = &mut state.subscriptions.accounts[0];
        a.proxy = Some("https://user:•••@example.org".into());
        a.proxy_editable = true;
        assert!(menu_tasks(a).iter().any(|(task, ..)| *task == AccountTask::Edit(Editor::Proxy)));
        open(&mut state, AccountTask::Edit(Editor::Proxy));
        let d = state.account_dialog.as_ref().unwrap();
        assert_eq!(d.editor_request(Editor::Proxy).unwrap().1, json!({"accountId":"work","proxy":""}));
    }

    #[test]
    fn signed_out_and_capped_accounts_do_not_offer_resets_or_picks() {
        let (_, state) = page();
        let mut a = state.subscriptions.accounts[0].clone();
        for status in ["signed_out", "limited"] {
            a.status = status.into();
            a.ceiling_hit = status == "limited";
            assert!(!a.selectable(false));
            assert!(!menu_tasks(&a).iter().any(|(task, ..)| *task == AccountTask::Redeem));
        }
        a.ceiling_hit = false;
        assert!(a.selectable(false));
        assert!(!a.selectable(true));
    }

    #[test]
    fn the_link_and_the_code_follow_the_provider() {
        let login = |family: &str, method: &str, url: Option<&str>, code_url: Option<&str>| LoginView {
            family: family.into(),
            method: method.into(),
            url: url.map(Into::into),
            code_url: code_url.map(Into::into),
            ..Default::default()
        };
        assert_eq!(sign_in_link(&login("claude", "code", Some("a"), Some("b"))), (Some("b"), true));
        assert_eq!(sign_in_link(&login("claude", "browser", Some("a"), Some("b"))), (Some("a"), false));
        assert_eq!(sign_in_link(&login("claude", "browser", None, Some("b"))), (Some("b"), true));
        assert_eq!(sign_in_link(&login("codex", "code", Some("a"), None)), (Some("a"), false));
    }
}
