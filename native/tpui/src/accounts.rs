//! Changes of subscription accounts: what the page asks `paseo-subscriptions` for, and the dialog
//! that is open for it.

use crate::client::UiCommand;
use crate::display::provider_label;
use crate::plugins::{LoginView, SubscriptionAccount};
use crate::state::{AppState, ConnectionState};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

pub const PLUGIN: &str = "paseo-subscriptions";
/// The families that `subscriptions.login.start` signs in. The others take an API key.
pub const SIGN_IN_FAMILIES: [&str; 5] = ["claude", "codex", "grok", "antigravity", "muse"];
/// The longest name of an account, in UTF-16 units.
pub const LONGEST_NAME: usize = 40;
const POLL: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountTask {
    Rename,
    Remove,
    Redeem,
    /// Of a new account, or again.
    SignIn,
}

impl AccountTask {
    const fn method(self) -> &'static str {
        match self {
            Self::Rename => "subscriptions.accounts.rename",
            Self::Remove => "subscriptions.accounts.remove",
            Self::Redeem => "subscriptions.accounts.redeem",
            Self::SignIn => "subscriptions.login.start",
        }
    }
}

#[derive(Clone, Debug)]
pub struct AccountDialog {
    pub task: AccountTask,
    pub family: String,
    /// Not there while a new account signs in.
    pub account_id: Option<String>,
    pub label: String,
    /// The new name, or the code from the sign-in page.
    pub text: String,
    /// The plugin has yet to answer.
    pub busy: bool,
    pub error: Option<String>,
    pub login: Option<LoginView>,
    polled: Option<Instant>,
}

/// Changes that the page showed before the plugin made them.
#[derive(Default)]
pub struct AccountChanges {
    before: Option<Vec<SubscriptionAccount>>,
    /// Sign-ins whose dialog was closed before the plugin named them.
    abandoned: u32,
    /// In-flight dialog RPCs abandoned when a busy dialog was closed (`method` -> count),
    /// preventing their late replies from corrupting a newly opened dialog.
    abandoned_methods: std::collections::HashMap<String, u32>,
    /// Number of optimistic account mutations currently awaiting plugin replies.
    pub(crate) in_flight_mutations: u32,
    /// Agents currently awaiting a `subscriptions.agents.account` switch reply.
    pub(crate) switching_agents: std::collections::HashSet<String>,
}

impl AppState {
    fn ask_accounts(&self, method: &str, input: Value) {
        self.send_cmd(UiCommand::PluginRpc { plugin_id: PLUGIN.into(), method: method.into(), input });
    }

    /// Keeps the accounts as they are now, until the plugin made or refused a change.
    pub fn keep_accounts(&mut self) {
        let accounts = &self.subscriptions.accounts;
        self.account_changes.before.get_or_insert_with(|| accounts.clone());
    }

    /// The plugin sent the accounts, so nothing is left to take back.
    pub fn accounts_read(&mut self) {
        self.account_changes.before = None;
        let Some(dialog) = &mut self.account_dialog else { return };
        let Some(login) = dialog.login.as_mut().filter(|login| login.is_open()) else { return };
        match self.subscriptions.logins.iter().find(|known| known.id == login.id) {
            Some(known) => *login = known.clone(),
            None => {
                login.step = "failed".into();
                login.message = Some("The daemon ended this sign-in. Start it again.".into());
            }
        }
        if login.step == "done" {
            let name = provider_label(&dialog.family);
            let is_new = dialog.account_id.is_none();
            self.account_dialog = None;
            self.show_toast(if is_new { format!("{name} account added") } else { "Signed in".to_owned() });
        }
    }

    pub fn open_account_dialog(&mut self, task: AccountTask, family: String, account: Option<&SubscriptionAccount>) {
        if task == AccountTask::SignIn && self.account_changes.abandoned > 0 {
            self.show_toast("The last sign-in is still being canceled. Try again in a moment.");
            return;
        }
        let label = account.map(|account| account.label.clone()).unwrap_or_default();
        self.account_dialog = Some(AccountDialog {
            task,
            family,
            account_id: account.map(|account| account.id.clone()),
            text: if task == AccountTask::Rename { label.clone() } else { String::new() },
            label,
            busy: false,
            error: None,
            login: None,
            polled: None,
        });
        if task == AccountTask::SignIn {
            // The sign-in page can answer to this computer only if the daemon runs here.
            let has_browser = self.subscriptions.browser_sign_in && self.sees_processes();
            self.start_sign_in(if has_browser { "browser" } else { "code" });
        }
    }

    fn is_dialog_ready(&mut self) -> bool {
        let is_connected = matches!(self.connection, ConnectionState::Connected(_));
        let Some(dialog) = self.account_dialog.as_mut().filter(|dialog| !dialog.busy) else { return false };
        dialog.error = (!is_connected).then(|| "The daemon is not connected.".to_owned());
        dialog.busy = is_connected;
        is_connected
    }

    pub fn start_sign_in(&mut self, method: &str) {
        if !self.is_dialog_ready() {
            return;
        }
        let Some(dialog) = &mut self.account_dialog else { return };
        let mut input = json!({ "family": dialog.family, "method": method });
        if let Some(id) = &dialog.account_id {
            input["accountId"] = json!(id);
        }
        dialog.text.clear();
        if let Some(login) = dialog.login.take().filter(LoginView::is_open) {
            self.ask_accounts("subscriptions.login.cancel", json!({ "loginId": login.id }));
        }
        self.ask_accounts("subscriptions.login.start", input);
    }

    /// Does what the open dialog asks about.
    pub fn confirm_account_dialog(&mut self) {
        let Some((method, input)) = self.account_dialog.as_ref().and_then(|dialog| {
            let text = dialog.text.trim();
            match (dialog.task, &dialog.login, &dialog.account_id) {
                (AccountTask::SignIn, Some(login), _) => Some((
                    "subscriptions.login.code",
                    json!({ "loginId": login.id, "code": text }),
                )),
                (AccountTask::Rename, _, Some(id)) => {
                    Some((dialog.task.method(), json!({ "accountId": id, "label": text })))
                }
                (AccountTask::Remove | AccountTask::Redeem, _, Some(id)) => {
                    Some((dialog.task.method(), json!({ "accountId": id })))
                }
                _ => None,
            }
        }) else {
            return;
        };
        if !self.is_dialog_ready() {
            return;
        }
        self.ask_accounts(method, input);
    }

    pub fn close_account_dialog(&mut self) {
        let Some(dialog) = self.account_dialog.take() else { return };
        if dialog.task == AccountTask::SignIn {
            match dialog.login {
                Some(login) if login.is_open() => {
                    if dialog.busy {
                        *self
                            .account_changes
                            .abandoned_methods
                            .entry("subscriptions.login.code".to_owned())
                            .or_insert(0) += 1;
                    }
                    self.ask_accounts("subscriptions.login.cancel", json!({ "loginId": login.id }));
                }
                None if dialog.busy => self.account_changes.abandoned += 1,
                _ => {}
            }
        } else if dialog.busy {
            *self
                .account_changes
                .abandoned_methods
                .entry(dialog.task.method().to_owned())
                .or_insert(0) += 1;
        }
    }

    /// Asks how an open sign-in goes on. Returns when to call this again.
    pub fn poll_sign_in(&mut self, now: Instant) -> Option<Duration> {
        let dialog = self.account_dialog.as_mut()?;
        dialog.login.as_ref().filter(|login| login.is_open())?;
        if dialog.polled.is_none_or(|at| now.duration_since(at) >= POLL) {
            dialog.polled = Some(now);
            self.ask_accounts("subscriptions.state", json!({ "refreshUsage": false }));
        }
        Some(POLL)
    }

    /// Takes the answer to a request about accounts. The state of the accounts is read after it.
    pub fn account_answered(&mut self, method: &str, result: Result<&Value, &str>) {
        let is_start = method == "subscriptions.login.start";
        if is_start && self.account_changes.abandoned > 0 {
            self.account_changes.abandoned -= 1;
            if let Some(id) = result.ok().and_then(|login| login.get("id")?.as_str()) {
                self.ask_accounts("subscriptions.login.cancel", json!({ "loginId": id }));
            }
            return;
        }
        if let Some(count) = self.account_changes.abandoned_methods.get_mut(method)
            && *count > 0
        {
            *count -= 1;
            if *count == 0 {
                self.account_changes.abandoned_methods.remove(method);
            }
            return;
        }
        if method.starts_with("subscriptions.accounts.") {
            self.account_changes.in_flight_mutations =
                self.account_changes.in_flight_mutations.saturating_sub(1);
        }
        let is_code = method == "subscriptions.login.code";
        let dialog = self.account_dialog.as_mut();
        let dialog = dialog.filter(|dialog| dialog.busy && (dialog.task.method() == method || is_code && dialog.login.is_some()));
        let Some(dialog) = dialog else {
            if let Err(reason) = result {
                if method == "subscriptions.login.cancel" {
                    log::warn!("could not cancel a sign-in: {reason}");
                    return;
                }
                if let Some(before) = self.account_changes.before.take() {
                    self.subscriptions.accounts = before;
                    self.subscriptions_revision = self.subscriptions_revision.wrapping_add(1);
                }
                self.show_toast(reason);
                self.ask_accounts("subscriptions.state", json!({ "refreshUsage": false }));
            }
            return;
        };
        dialog.busy = false;
        let output = match result {
            Ok(output) => output,
            Err(reason) => {
                dialog.error = Some(reason.to_owned());
                return;
            }
        };
        if is_start || is_code {
            match serde_json::from_value::<LoginView>(output.clone()) {
                Ok(login) => {
                    dialog.login = Some(login);
                    dialog.text.clear();
                    dialog.polled = None;
                }
                Err(error) => dialog.error = Some(format!("The plugin sent an answer that this app does not know: {error}")),
            }
            return;
        }
        let message = match dialog.task {
            AccountTask::Rename => format!("Renamed to {}", dialog.text.trim()),
            AccountTask::Remove => format!("Removed {}", dialog.label),
            _ => match output.get("message").and_then(Value::as_str) {
                Some(message) => message.to_owned(),
                None => "The plugin did not say whether it used the reset. Refresh the usage to check.".to_owned(),
            },
        };
        self.account_dialog = None;
        self.show_toast(message);
    }

    /// The daemon will not answer what was asked before the connection dropped.
    pub fn accounts_disconnected(&mut self) {
        self.account_changes.abandoned = 0;
        self.account_changes.abandoned_methods.clear();
        self.account_changes.in_flight_mutations = 0;
        self.account_changes.switching_agents.clear();
        if let Some(before) = self.account_changes.before.take() {
            self.subscriptions.accounts = before;
            self.subscriptions_revision = self.subscriptions_revision.wrapping_add(1);
        }
        let Some(dialog) = self.account_dialog.as_mut().filter(|dialog| dialog.busy) else { return };
        dialog.busy = false;
        dialog.error = Some(match dialog.task {
            // A second try could use up another one.
            AccountTask::Redeem => "The connection dropped. The reset may be used already, so check the limits first.".into(),
            _ => "The connection dropped. Check the account before you try again.".into(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::{DaemonClientHandle, DaemonEvent};
    use tokio::sync::mpsc::UnboundedReceiver;

    struct Page {
        state: AppState,
        sent: UnboundedReceiver<UiCommand>,
        events: crossbeam_channel::Sender<DaemonEvent>,
    }

    impl Page {
        fn new() -> Self {
            let (cmd_tx, sent) = tokio::sync::mpsc::unbounded_channel();
            let (events, event_rx) = crossbeam_channel::unbounded();
            let mut state = AppState::new(
                "ws://elsewhere.invalid/ws".into(),
                None,
                crate::theme::ThemeKind::PaseoDark,
                fastframe_text::detect(),
                Some(DaemonClientHandle { cmd_tx, event_rx }),
                crate::config::AppConfig::default(),
            );
            state.connection = ConnectionState::Connected(Default::default());
            let mut page = Self { state, sent, events };
            page.accounts(json!([]));
            page
        }

        fn accounts(&mut self, logins: Value) {
            let accounts = json!([{ "id": "main", "family": "claude", "label": "Main", "kind": "main", "isDefault": true },
                { "id": "work", "family": "claude", "label": "Work", "kind": "added" }]);
            self.answer("subscriptions.state", Ok(json!({ "accounts": accounts, "logins": logins })));
        }

        fn answer(&mut self, method: &str, result: Result<Value, &str>) {
            let (plugin_id, method, refresh_usage) = (PLUGIN.to_owned(), method.to_owned(), false);
            let event = match result {
                Ok(output) => DaemonEvent::PluginRpcResponse { plugin_id, method, refresh_usage, output },
                Err(reason) => DaemonEvent::PluginRpcFailed { plugin_id, method, refresh_usage, reason: reason.into() },
            };
            self.events.send(event).unwrap();
            self.state.drain_daemon_events(&egui::Context::default());
        }

        fn open(&mut self, task: AccountTask, id: Option<&str>) {
            let account = self.state.subscriptions.accounts.iter().find(|account| Some(account.id.as_str()) == id).cloned();
            self.state.open_account_dialog(task, "claude".into(), account.as_ref());
        }

        /// The requests since the last call, without those for the accounts.
        fn sent(&mut self) -> Vec<(String, Value)> {
            let all = std::iter::from_fn(|| self.sent.try_recv().ok());
            let calls = all.filter_map(|command| match command {
                UiCommand::PluginRpc { method, input, .. } if method != "subscriptions.state" => Some((method, input)),
                _ => None,
            });
            calls.collect()
        }

        fn toast(&mut self) -> String {
            self.state.toast.take().map(|(text, _)| text).unwrap_or_default()
        }
    }

    fn login(step: &str) -> Value {
        json!({ "id": "l1", "family": "claude", "method": "code", "accountId": null, "step": step, "codeUrl": "https://claude.ai/code" })
    }

    #[test]
    fn a_new_account_signs_in_with_a_code() {
        let mut page = Page::new();
        page.open(AccountTask::SignIn, None);
        assert_eq!(page.sent(), [("subscriptions.login.start".into(), json!({ "family": "claude", "method": "code" }))]);
        page.answer("subscriptions.login.start", Ok(login("waiting")));
        let now = Instant::now();
        assert_eq!(page.state.poll_sign_in(now), Some(POLL));
        page.state.account_dialog.as_mut().unwrap().text = " abc#1 ".into();
        page.state.confirm_account_dialog();
        assert_eq!(page.sent(), [("subscriptions.login.code".into(), json!({ "loginId": "l1", "code": "abc#1" }))]);
        page.answer("subscriptions.login.code", Ok(login("verifying")));
        page.accounts(json!([login("done")]));
        assert!(page.state.account_dialog.is_none());
        assert_eq!(page.toast(), "Claude account added");
    }

    #[test]
    fn closing_the_dialog_cancels_the_sign_in_also_before_it_has_a_name() {
        let mut page = Page::new();
        page.open(AccountTask::SignIn, Some("work"));
        assert_eq!(page.sent()[0].1["accountId"], "work");
        page.state.close_account_dialog();
        page.open(AccountTask::SignIn, None);
        assert!(page.state.account_dialog.is_none(), "one sign-in at a time");
        assert!(page.sent().is_empty());
        page.answer("subscriptions.login.start", Ok(login("waiting")));
        assert_eq!(page.sent(), [("subscriptions.login.cancel".into(), json!({ "loginId": "l1" }))]);
        page.open(AccountTask::SignIn, None);
        page.answer("subscriptions.login.start", Ok(login("waiting")));
        page.sent();
        page.state.close_account_dialog();
        assert_eq!(page.sent()[0].0, "subscriptions.login.cancel");
    }

    #[test]
    fn a_sign_in_that_the_daemon_forgot_failed() {
        let mut page = Page::new();
        page.open(AccountTask::SignIn, None);
        page.answer("subscriptions.login.start", Ok(login("waiting")));
        page.accounts(json!([]));
        assert_eq!(page.state.account_dialog.as_ref().unwrap().login.as_ref().unwrap().step, "failed");
        assert_eq!(page.state.poll_sign_in(Instant::now()), None);
    }

    #[test]
    fn a_refused_change_keeps_the_dialog_and_its_text() {
        let mut page = Page::new();
        page.open(AccountTask::Rename, Some("work"));
        page.state.account_dialog.as_mut().unwrap().text = "Office".into();
        page.state.confirm_account_dialog();
        page.state.confirm_account_dialog();
        assert_eq!(page.sent(), [("subscriptions.accounts.rename".into(), json!({ "accountId": "work", "label": "Office" }))]);
        page.answer("subscriptions.accounts.rename", Err("Another account has this name"));
        let dialog = page.state.account_dialog.as_ref().unwrap();
        assert_eq!((dialog.text.as_str(), dialog.error.as_deref()), ("Office", Some("Another account has this name")));
        page.state.confirm_account_dialog();
        page.answer("subscriptions.accounts.rename", Ok(json!({ "ok": true })));
        assert_eq!(page.toast(), "Renamed to Office");
    }

    #[test]
    fn a_reset_is_asked_for_once_and_reports_what_the_plugin_says() {
        let mut page = Page::new();
        page.open(AccountTask::Redeem, Some("work"));
        assert!(page.sent().is_empty(), "opening the dialog uses nothing");
        page.state.confirm_account_dialog();
        page.state.confirm_account_dialog();
        assert_eq!(page.sent().len(), 1);
        page.state.accounts_disconnected();
        assert!(page.state.account_dialog.as_ref().unwrap().error.as_ref().unwrap().contains("may be used already"));
        page.state.confirm_account_dialog();
        page.answer("subscriptions.accounts.redeem", Ok(json!({ "outcome": "not_limited", "message": "Kept: Work is not at a limit." })));
        assert_eq!(page.toast(), "Kept: Work is not at a limit.");
    }

    #[test]
    fn a_switch_goes_back_when_the_plugin_refuses_it() {
        let mut page = Page::new();
        page.state.keep_accounts();
        page.state.subscriptions.accounts[1].disabled = true;
        page.answer("subscriptions.accounts.enabled", Err("Agents run on it"));
        assert!(!page.state.subscriptions.accounts[1].disabled);
        assert_eq!(page.toast(), "Agents run on it");
        page.state.keep_accounts();
        page.state.subscriptions.accounts[1].disabled = true;
        page.state.accounts_disconnected();
        assert!(!page.state.subscriptions.accounts[1].disabled);
    }
}
