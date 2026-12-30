//! Provider and registry forms for the Subscriptions page.

use super::*;
use crate::accounts::Editor;
use crate::plugins::SubscriptionsStateView;
use crate::ui::widgets::{checkbox, hairline, segmented_control};
use serde_json::{Value, json};

pub(super) enum Step {
    Open(AccountTask, Option<String>),
    Query(&'static str, Value),
}

fn string(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

fn field(ui: &mut Ui, p: &Palette, data: &mut Value, key: &str, label: &str) {
    let password = matches!(key, "key" | "proxy" | "accessKeyId" | "secretAccessKey" | "sessionToken");
    let mut text = string(&data[key]).to_owned();
    ui.label(muted(p, label));
    let response =
        text_field(ui, p, key, &mut text, "", ui.available_width(), FieldStyle { password, ..Default::default() });
    ui.ctx().accesskit_node_builder(response.id, |node| node.set_label(label));
    if response.changed() {
        data[key] = Value::String(text);
    }
}

fn check(ui: &mut Ui, p: &Palette, data: &mut Value, key: &str, label: &str) {
    let mut on = data[key].as_bool().unwrap_or_default();
    checkbox(ui, p, &mut on, label);
    data[key] = json!(on);
}

fn choice(ui: &mut Ui, p: &Palette, data: &mut Value, key: &str, label: &str, choices: &[(&str, &str)]) {
    ui.label(muted(p, label));
    if let Some(selected) = segmented_control(ui, p, choices, string(&data[key])) {
        data[key] = json!(selected);
    }
}

fn number(ui: &mut Ui, p: &Palette, v: &mut Value, label: &str, min: i64, max: i64) {
    let n = v.as_i64().unwrap_or(min);
    ui.horizontal(|ui| {
        ui.label(muted(p, label));
        if ui
            .add_enabled_ui(n > min, |ui| IconButton::new(Icon::Minus, &format!("Decrease {label}")).show(ui, p))
            .inner
            .clicked()
        {
            *v = json!(n - 1);
        }
        ui.label(n.to_string());
        if ui
            .add_enabled_ui(n < max, |ui| IconButton::new(Icon::Plus, &format!("Increase {label}")).show(ui, p))
            .inner
            .clicked()
        {
            *v = json!(n + 1);
        }
    });
}

fn secondary(ui: &mut Ui, p: &Palette, label: &str) -> bool {
    TextButton::new(ButtonKind::Secondary, label).show(ui, p).clicked()
}

fn settings(ui: &mut Ui, p: &Palette, v: &mut Value, subs: &SubscriptionsStateView) {
    for (key, label) in [
        ("autoSwitch", "Move agents when an account reaches its limit"),
        ("moveAgentsOnDefaultChange", "Move unpinned agents when the default changes"),
        ("autoContinue", "Resume interrupted turns after a switch or reset"),
        ("autoResumeAfterLimit", "Resume when a limit resets"),
        ("autoRedeem", "Spend a banked reset when all accounts are limited"),
        ("useCredits", "Spend ChatGPT credits past the limit"),
        ("paidApiFallback", "Allow paid API fallback when subscriptions run out"),
        ("codexSameConversation", "Keep the same Codex conversation when switching"),
        ("balanceNewAgents", "Balance new agents across accounts"),
    ] {
        check(ui, p, v, key, label);
    }
    if v["balanceNewAgents"] == true {
        choice(
            ui,
            p,
            v,
            "routingStrategy",
            "Routing strategy",
            &[("usage", "Quota"), ("soonest", "Reset"), ("weighted", "Weight"), ("fill_first", "Fill first")],
        );
    }
    number(ui, p, &mut v["failoverRetries"], "Failover retries", 0, 3);
    field(ui, p, v, "continuePrompt", "Resume prompt");
    check(ui, p, v, "forkOtherProvider", "Continue in a new agent when all accounts are limited");
    choice(ui, p, v, "claudeForkDestination", "Continue Claude on", &[("codex", "Codex"), ("opencode", "OpenCode")]);
    field(ui, p, v, "forkOpenCodeModel", "OpenCode model ID (blank for default)");
    field(ui, p, v, "forkOpenCodeThinking", "OpenCode thinking option");
    hairline(ui, p);
    ui.label("Model fallbacks for new agents");
    if !v["modelFallbacks"].is_array() {
        v["modelFallbacks"] = json!([]);
    }
    let legacy = v["modelFallback"].take();
    if let Some(rules) = v["modelFallbacks"].as_array_mut() {
        if legacy.is_object()
            && !rules.iter().any(|r| r["provider"] == legacy["provider"] && r["from"] == legacy["from"])
        {
            rules.push(legacy);
        }
        let mut remove = None;
        for (i, rule) in rules.iter_mut().enumerate() {
            ui.push_id(("rule", i), |ui| {
                choice(
                    ui,
                    p,
                    rule,
                    "provider",
                    "Provider",
                    &[("claude", "Claude"), ("codex", "Codex"), ("antigravity", "Antigravity")],
                );
                field(ui, p, rule, "from", "Unavailable model");
                field(ui, p, rule, "to", "Replacement model");
                if secondary(ui, p, "Remove rule") {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            rules.remove(i);
        }
        if rules.len() < 16 && secondary(ui, p, "Add rule") {
            rules.push(json!({"provider":"claude","from":"","to":""}));
        }
    }
    hairline(ui, p);
    for (key, label) in [
        ("showComposerPill", "Show accounts in the composer"),
        ("keepComposerPill", "Keep account visible when the regular control is hidden"),
        ("shareMcpSignIns", "Copy MCP sign-ins between Claude accounts"),
        ("reminderAlerts", "Notify before renewals and reset expiry"),
    ] {
        check(ui, p, v, key, label);
    }
    if subs.setup.get("claudeConfigDirs") == Some(&Value::Bool(true)) {
        check(ui, p, v, "routeClaudeConfigDirs", "Route provider-specific Claude folders");
    }
    number(ui, p, &mut v["usageAlert"], "Usage alert % (0 turns alerts off)", 0, 100);
    ui.label("Account alerts");
    for a in &subs.accounts {
        ui.push_id(&a.id, |ui| {
            if v["usageAlerts"].get(&a.id).is_some() {
                number(ui, p, &mut v["usageAlerts"][&a.id], &a.label, 0, 100);
                if secondary(ui, p, "Use default alert") {
                    v["usageAlerts"].as_object_mut().unwrap().remove(&a.id);
                }
            } else if secondary(ui, p, &format!("Customize {}", a.label)) {
                v["usageAlerts"][&a.id] = v["usageAlert"].clone();
            }
        });
    }
}

pub(super) fn editor(
    ui: &mut Ui,
    p: &Palette,
    d: &mut AccountDialog,
    kind: Editor,
    subs: &SubscriptionsStateView,
    a: Option<&SubscriptionAccount>,
) -> Option<Step> {
    use Editor::*;
    let mut step = None;
    let family = d.family.as_str();
    let adding = d.account_id.is_none();
    let f = &mut d.form;
    let v = &mut f.values;
    let mut open = |task| step = Some(Step::Open(task, None));
    if matches!(kind, Api | Bedrock | Azure | Vertex) {
        wrapped(ui, muted(p, "Billed per use. Credentials are stored on the daemon host."));
        if adding || kind == Vertex {
            field(ui, p, v, "label", "Account name");
        } else {
            wrapped(ui, muted(p, "Leave secret fields blank to keep the saved credentials."));
        }
    }
    match kind {
        Add => {
            if family != "pi" {
                if family == "claude" {
                    field(ui, p, v, "proxy", "Proxy for sign-in and agents (optional)");
                    check(ui, p, v, "shareSessions", "Share the CLI sessions folder");
                }
                if secondary(ui, p, "Sign in with a subscription") {
                    open(AccountTask::SignIn);
                }
            }
            for (show, to, label) in [
                (
                    matches!(family, "claude" | "codex" | "pi" | "antigravity"),
                    Api,
                    if family == "antigravity" { "Gateway API key" } else { "API key or token" },
                ),
                (family == "codex", Azure, "Azure OpenAI"),
                (family == "claude", Bedrock, "AWS Bedrock"),
                (matches!(family, "claude" | "antigravity" | "pi"), Vertex, "Vertex AI"),
                (matches!(family, "claude" | "pi"), Import, "Import a signed-in folder"),
            ] {
                if show && secondary(ui, p, label) {
                    open(AccountTask::Edit(to));
                }
            }
        }
        Api | Azure | Bedrock | Vertex => {
            match kind {
                Api | Azure => {
                    if kind == Azure {
                        field(ui, p, v, "endpoint", "Azure OpenAI endpoint");
                    } else if family != "codex" {
                        field(
                            ui,
                            p,
                            v,
                            "baseUrl",
                            if family == "antigravity" {
                                "Gemini-compatible gateway URL"
                            } else {
                                "Base URL (blank for Anthropic)"
                            },
                        );
                    }
                    if kind == Api && family == "claude" {
                        choice(
                            ui,
                            p,
                            v,
                            "keyKind",
                            "Credential type",
                            &[("api_key", "API key"), ("auth_token", "Bearer token")],
                        );
                        check(ui, p, v, "disableTelemetry", "Disable telemetry");
                        check(ui, p, v, "disableErrorReporting", "Disable error reporting");
                        check(ui, p, v, "disableNonessentialTraffic", "Only send model traffic");
                    }
                    field(ui, p, v, "key", "API key or token");
                    if adding && family != "codex" {
                        field(ui, p, v, "proxy", "Proxy (optional)");
                    }
                }
                Bedrock => {
                    field(ui, p, v, "region", "AWS region");
                    choice(
                        ui,
                        p,
                        v,
                        "source",
                        "Credentials",
                        &[("host", "Host"), ("profile", "Profile"), ("keys", "Keys")],
                    );
                    if v["source"] == "profile" {
                        field(ui, p, v, "profile", "AWS profile");
                    }
                    if v["source"] == "keys" {
                        field(ui, p, v, "accessKeyId", "Access key ID");
                        field(ui, p, v, "secretAccessKey", "Secret access key");
                        field(ui, p, v, "sessionToken", "Session token (optional)");
                    }
                    for (key, name) in
                        [("model", "Default model"), ("opus", "Opus"), ("sonnet", "Sonnet"), ("haiku", "Haiku")]
                    {
                        field(ui, p, &mut v["models"], key, name);
                    }
                }
                Vertex => {
                    field(ui, p, v, "credentialsPath", "Service account JSON file path on host");
                    field(ui, p, v, "project", "Project");
                    field(ui, p, v, "region", "Region");
                    check(ui, p, v, "openCode", "Use with OpenCode");
                    if family == "pi" || v["openCode"] == true {
                        field(ui, p, v, "model", "Model ID");
                    }
                    if secondary(ui, p, "Discover endpoints") {
                        let mut input = json!({"project":v["project"],"region":v["region"]});
                        if let Some(id) = &d.account_id {
                            input["accountId"] = json!(id);
                        }
                        step = Some(Step::Query("subscriptions.vertex", input));
                    }
                    for item in f.result.as_array().into_iter().flatten() {
                        wrapped(
                            ui,
                            muted(
                                p,
                                format!(
                                    "{} · {} · {}%",
                                    string(&item["name"]),
                                    string(&item["endpoint"]),
                                    item["traffic"]
                                ),
                            ),
                        );
                    }
                }
                _ => {}
            }
            if adding && family == "claude" && matches!(kind, Api | Bedrock) {
                check(ui, p, v, "shareSessions", "Share the CLI sessions folder");
            }
            if !adding && matches!(kind, Azure | Bedrock) {
                prices(ui, p, v, &mut f.choice);
            }
        }
        Import => {
            field(ui, p, v, "path", "Account folder on host");
            for path in subs.setup.get("unclaimedHomes").and_then(Value::as_array).into_iter().flatten() {
                if secondary(ui, p, string(path)) {
                    v["path"] = path.clone();
                }
            }
        }
        Homes => {
            wrapped(
                ui,
                muted(p, "The plugin moves existing account folders. Clear the field to restore the default location."),
            );
            field(ui, p, v, "dir", "Folder on host");
        }
        Migrate => wrapped(ui, muted(p, "Move the existing Claude launcher scripts to the plugin launcher folder.")),
        Proxy => {
            if let Some(a) = a {
                wrapped(ui, muted(p, format!("Current proxy · {}", a.proxy.as_deref().unwrap_or("Inherited"))));
                details(ui, p, a, &["inheritedProxy", "proxyFile", "proxyFollowers", "proxyBlocked"]);
            }
            if a.is_some_and(|a| a.proxy.is_some()) {
                let mut clear = f.choice == "clear";
                checkbox(ui, p, &mut clear, "Remove the proxy and inherit the host settings");
                f.choice = if clear { "clear".into() } else { String::new() };
            }
            if f.choice != "clear" {
                field(ui, p, v, "proxy", "New HTTP or HTTPS proxy with optional credentials");
            }
        }
        Sessions => wrapped(
            ui,
            muted(
                p,
                if v["shared"] == true {
                    "Share the CLI sessions folder with this account?"
                } else {
                    "Use a separate sessions folder for this account?"
                },
            ),
        ),
        Priority => {
            number(ui, p, &mut v["priority"], "Priority (0 for automatic)", 0, 9);
            if v["priority"] == 0 {
                v["priority"] = Value::Null;
            }
            number(ui, p, &mut v["weight"], "Rotation weight", 1, 9);
            ui.label(muted(p, "Skip models (comma separated)"));
            let resp = text_field(ui, p, "excluded", &mut d.text, "", ui.available_width(), FieldStyle::default());
            if resp.changed() {
                v["excludedModels"] =
                    json!(d.text.split(',').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>());
            }
        }
        Ceiling => {
            for w in a.and_then(|a| a.usage.as_ref()).into_iter().flat_map(|u| &u.windows) {
                let selected = v["windowId"] == w.id;
                if menu_row(ui, p, MenuRow { label: &w.label, selected, ..Default::default() }).clicked() {
                    v["windowId"] = json!(w.id);
                    v["percent"] = json!(a.unwrap().ceiling(w) as u8);
                }
            }
            if v["windowId"].is_string() {
                number(ui, p, &mut v["percent"], "Maximum % (100 clears)", 1, 100);
            }
        }
        Fast => {
            field(ui, p, v, "until", "Fast through YYYY-MM-DD (blank to clear)");
            field(ui, p, v, "zone", "Time zone");
        }
        Plan => plan(ui, p, v, a.is_some_and(SubscriptionAccount::is_api)),
        Preferences => settings(ui, p, v, subs),
        Backups => {
            wrapped(ui, muted(p, "The plugin backs up the current registry before restoring a snapshot."));
            if f.result["backups"].as_array().is_some_and(Vec::is_empty) {
                ui.label("No registry backups");
            }
            for b in f.result["backups"].as_array().into_iter().flatten() {
                let name = string(&b["name"]);
                let title = format!("{} · {} accounts", b["at"].as_str().unwrap_or(name), b["accountCount"]);
                if menu_row(ui, p, MenuRow { label: &title, selected: f.choice == name, ..Default::default() })
                    .clicked()
                {
                    f.choice = name.into();
                }
                if f.choice == name {
                    for (key, label) in [("labels", "Accounts"), ("addedLabels", "Added"), ("removedLabels", "Removed")]
                    {
                        let labels = b[key].as_array().into_iter().flatten().map(string).collect::<Vec<_>>();
                        if !labels.is_empty() {
                            wrapped(ui, muted(p, format!("{label} · {}", labels.join(", "))));
                        }
                    }
                }
            }
        }
        Activity => {
            if f.result["events"].as_array().is_some_and(Vec::is_empty) {
                ui.label("No recent routing activity");
            }
            for e in f.result["events"].as_array().into_iter().flatten() {
                wrapped(
                    ui,
                    RichText::new(format!(
                        "{} · {} · {}",
                        clock_time(string(&e["at"])),
                        string(&e["kind"]),
                        string(&e["accountLabel"])
                    ))
                    .color(p.foreground),
                );
                wrapped(ui, muted(p, string(&e["reason"])));
            }
        }
        Preview => {
            field(ui, p, v, "model", "Model ID");
            ui.label(muted(p, "Simulate an unavailable account"));
            for account in subs.accounts.iter().filter(|a| a.family == family) {
                let selected = v["unavailable"] == account.id;
                if menu_row(ui, p, MenuRow { label: &account.label, selected, ..Default::default() }).clicked() {
                    v["unavailable"] = json!(if selected { "" } else { &account.id });
                }
            }
            if f.loaded {
                let selected = string(&f.result["selected"]);
                ui.label(format!("Selected · {}", if selected.is_empty() { "None" } else { selected }));
                for r in f.result["reasons"].as_array().into_iter().flatten() {
                    wrapped(ui, muted(p, format!("{} · {}", string(&r["label"]), string(&r["reason"]))));
                }
            }
        }
        Family => {
            if matches!(family, "claude" | "pi") {
                let key = if family == "pi" { "piHomes" } else { "claudeHomes" };
                if let Some(dir) = subs.setup.get(key).and_then(|item| item["dir"].as_str()) {
                    wrapped(ui, muted(p, dir));
                }
                if secondary(ui, p, "Change account folder") {
                    open(AccountTask::Edit(Homes));
                }
                if let Some(dir) =
                    subs.setup.get(if family == "pi" { "piLaunchers" } else { "launchers" }).and_then(Value::as_str)
                {
                    wrapped(ui, muted(p, format!("Terminal launchers · {dir}")));
                }
                if family == "claude"
                    && subs.setup.contains_key("launcherMigration")
                    && secondary(ui, p, "Move launchers")
                {
                    open(AccountTask::Edit(Migrate));
                }
            }
            if secondary(ui, p, "Edit card order") {
                open(AccountTask::Edit(Order));
            }
            ui.label(muted(p, "Apply to the whole provider"));
            for (key, label) in [
                ("clear_limits", "Clear limits"),
                ("enable_all", "Enable all"),
                ("pause_non_default", "Pause non-default accounts"),
            ] {
                if family == "pi" && key == "pause_non_default" {
                    continue;
                }
                if menu_row(ui, p, MenuRow { label, selected: f.choice == key, ..Default::default() }).clicked() {
                    f.choice = key.into();
                }
            }
        }
        Order => {
            let mut ids = v[family].as_array().cloned().unwrap_or_default();
            let accounts = || subs.accounts.iter().filter(|a| a.family == family);
            ids.retain(|id| accounts().any(|a| a.id == string(id)));
            for a in accounts() {
                if !ids.iter().any(|id| id == &a.id) {
                    ids.push(json!(a.id));
                }
            }
            for i in 0..ids.len() {
                if let Some(a) = accounts().find(|a| a.id == string(&ids[i])) {
                    ui.horizontal(|ui| {
                        if i > 0 && IconButton::new(Icon::ArrowUp, "Move up").show(ui, p).clicked() {
                            ids.swap(i, i - 1);
                        }
                        if i + 1 < ids.len() && IconButton::new(Icon::ArrowDown, "Move down").show(ui, p).clicked() {
                            ids.swap(i, i + 1);
                        }
                        ui.label(&a.label);
                    });
                }
            }
            v[family] = Value::Array(ids);
        }
        HideCli => {
            v["hidden"] = json!(!subs.hide_cli_logins);
            wrapped(
                ui,
                muted(
                    p,
                    if subs.hide_cli_logins {
                        "Show CLI logins again?"
                    } else {
                        "Hide eligible CLI logins and move their agents to other accounts?"
                    },
                ),
            );
        }
        Fork => {
            wrapped(
                ui,
                muted(
                    p,
                    format!(
                        "Send this conversation to a new agent on {}?",
                        if v["destination"] == "opencode" { "OpenCode" } else { "the other provider" }
                    ),
                ),
            );
        }
        Details => {
            if let Some(a) = a {
                wrapped(
                    ui,
                    muted(
                        p,
                        format!(
                            "{} · {}",
                            if a.kind == "main" { "CLI login" } else { "Managed account" },
                            a.status.replace('_', " ")
                        ),
                    ),
                );
                if let Some(proxy) = &a.proxy {
                    wrapped(ui, muted(p, format!("Proxy · {proxy}")));
                }
                if let Some(shared) = a.sessions_shared {
                    wrapped(ui, muted(p, if shared { "Shared CLI sessions" } else { "Separate sessions folder" }));
                }
                if let Some(hint) = a
                    .api
                    .as_ref()
                    .or(a.bedrock.as_ref())
                    .or(a.azure.as_ref())
                    .and_then(|v| v["keyHint"].as_str())
                    .filter(|s| !s.is_empty())
                {
                    wrapped(ui, muted(p, format!("Key ending in {hint}")));
                }
                if a.is_api() {
                    wrapped(
                        ui,
                        muted(
                            p,
                            if subs.paid_api_fallback
                                && (a.fallback_eligible || a.azure.is_some() || a.bedrock.is_some())
                            {
                                "Paid fallback on"
                            } else {
                                "Used when selected or set as default"
                            },
                        ),
                    );
                }
                if !a.excluded_models.is_empty() {
                    wrapped(ui, muted(p, format!("Skipped models · {}", a.excluded_models.join(", "))));
                }
                if let Some(err) = &a.api_error {
                    wrapped(ui, RichText::new(err).color(p.status_danger));
                }
                if let Some(note) = usage_note(a) {
                    wrapped(ui, muted(p, note));
                }
                details(
                    ui,
                    p,
                    a,
                    &["home", "launcher", "inheritedProxy", "proxyBlocked", "egress", "moving", "uncounted"],
                );
                for item in a.details.get("scopeHomes").and_then(Value::as_array).into_iter().flatten() {
                    let folder = string(&item["folder"]);
                    wrapped(ui, muted(p, folder));
                    if item["signedIn"] == true {
                        ui.label("Signed in");
                    } else if secondary(ui, p, "Sign in for this folder") {
                        step = Some(Step::Open(AccountTask::SignIn, Some(folder.into())));
                    }
                }
            }
        }
    }
    step
}

fn details(ui: &mut Ui, p: &Palette, a: &SubscriptionAccount, keys: &[&str]) {
    for key in keys {
        if let Some(value) = a.details.get(*key).filter(|v| !v.is_null()) {
            let values = if let Some(map) = value.as_object() {
                map.values().filter_map(Value::as_str).collect::<Vec<_>>().join(" · ")
            } else if let Some(list) = value.as_array() {
                list.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")
            } else {
                value.as_str().map(str::to_owned).unwrap_or_else(|| value.to_string())
            };
            if !values.is_empty() {
                wrapped(ui, muted(p, format!("{} · {values}", crate::display::capitalize(key))));
            }
        }
    }
}

fn rates(ui: &mut Ui, p: &Palette, v: &mut Value) {
    ui.label(muted(p, "USD per million tokens"));
    for (key, label) in
        [("input", "Input"), ("cachedInput", "Cached input"), ("cacheWrite", "Cache writes"), ("output", "Output")]
    {
        decimal(ui, p, v, key, label);
    }
}

fn decimal(ui: &mut Ui, p: &Palette, v: &mut Value, key: &str, label: &str) {
    if v[key].is_number() {
        v[key] = json!(v[key].to_string());
    }
    field(ui, p, v, key, label);
}

fn prices(ui: &mut Ui, p: &Palette, v: &mut Value, model: &mut String) {
    ui.label(muted(p, "Model or deployment name"));
    text_field(ui, p, "model_price", model, "", ui.available_width(), FieldStyle::default());
    if !model.trim().is_empty() && secondary(ui, p, "Add price") {
        if v["prices"].get(model.trim()).is_none() {
            v["prices"][model.trim()] = json!({});
        }
        model.clear();
    }
    if let Some(prices) = v["prices"].as_object_mut() {
        prices.retain(|name, price| {
            ui.push_id(name, |ui| {
                ui.label(name.as_str());
                rates(ui, p, price);
                !secondary(ui, p, "Clear model prices")
            })
            .inner
        });
    }
}

fn plan(ui: &mut Ui, p: &Palette, v: &mut Value, api: bool) {
    let plan = &mut v["plan"];
    if plan.is_null() {
        if secondary(ui, p, if api { "Add API budget" } else { "Set renewal date" }) {
            *plan = if api {
                json!({"kind":"budget","usd":0,"day":1,"time":"00:00","zone":"UTC","input":0,"output":0,"cachedInput":0,"cacheWrite":0})
            } else {
                json!({"kind":"renewal","date":"","estimated":false})
            };
        }
    } else {
        if plan["kind"] == "budget" {
            decimal(ui, p, plan, "usd", "Monthly budget in USD");
            number(ui, p, &mut plan["day"], "Billing day", 1, 31);
            field(ui, p, plan, "time", "Reset time (HH:MM)");
            field(ui, p, plan, "zone", "Time zone");
            rates(ui, p, plan);
        } else {
            field(ui, p, plan, "date", "Renewal date (YYYY-MM-DD)");
            check(ui, p, plan, "estimated", "Estimated date");
        }
        if secondary(ui, p, "Clear plan") {
            *plan = Value::Null;
        }
    }
}
