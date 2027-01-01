use super::*;
use crate::manager::tests::connected_state_with_manager;
use tokio::sync::mpsc::UnboundedReceiver;

fn with_plugins(ids: &[&str]) -> (AppState, UnboundedReceiver<UiCommand>, egui::Context) {
    let (mut state, rx) = connected_state_with_manager();
    state.config.experimental_aot_plugins = true;
    for id in ids {
        state.aot_plugins.show_output(id, json!({ "screens": [] }));
    }
    (state, rx, egui::Context::default())
}

fn send(state: &mut AppState, ctx: &egui::Context, mut payload: Value) {
    payload["domain"] = "plugins".into();
    let request = ManagerUiAction { id: "test-call".into(), kind: "surface".into(), payload };
    state.apply_manager_action(ctx, &request);
}

fn replies(rx: &mut UnboundedReceiver<UiCommand>) -> Vec<Value> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|cmd| match cmd {
            UiCommand::PluginRpc { method, input, .. } if method == "manager.ui.reply" => Some(input["result"].clone()),
            _ => None,
        })
        .collect()
}

fn waiting(state: &AppState) -> Vec<(u64, String)> {
    state.manager.plugin_actions.requests.iter().flat_map(|r| r.waiting.clone()).collect()
}

fn catalog() -> Value {
    json!({ "actions": [
        { "id": "notes.list", "title": "Notes list", "description": "", "effect": "read", "input": { "type": "object" } },
        { "id": "notes.wipe", "title": "Notes wipe", "description": "Delete all", "effect": "change", "input": {} },
        { "id": "notes.odd", "title": "Odd", "description": "" },
    ]})
}

/// Answers the only call that waits.
fn answer(state: &mut AppState, ctx: &egui::Context, answer: Result<Value, String>) {
    let [(call, plugin)] = waiting(state).try_into().expect("one call");
    state.answer_plugin_action(ctx, &plugin, call, answer);
}

#[test]
fn a_list_waits_for_every_plugin_and_filters() {
    let (mut state, mut rx, ctx) = with_plugins(&["a", "b"]);
    send(&mut state, &ctx, json!({ "action": "list", "query": "WIPE" }));
    let calls = waiting(&state);
    assert_eq!(calls.len(), 2);
    state.answer_plugin_action(&ctx, &calls[1].1, calls[1].0, Ok(catalog()));
    assert!(replies(&mut rx).is_empty());
    state.answer_plugin_action(&ctx, &calls[0].1, calls[0].0, Ok(catalog()));
    let reply = replies(&mut rx).pop().expect("reply");
    let found = reply["data"]["actions"].as_array().unwrap();
    assert_eq!(found.iter().map(|a| a["pluginId"].as_str().unwrap()).collect::<Vec<_>>(), ["a", "b"]);
    assert!(found.iter().all(|a| a["actionId"] == "notes.wipe" && a.get("input").is_none()));
    assert!(waiting(&state).is_empty());
}

#[test]
fn only_a_declared_read_runs_without_confirmation() {
    for (action, confirm, runs) in [
        ("notes.list", false, true),
        ("notes.wipe", false, false),
        ("notes.wipe", true, true),
        ("notes.odd", false, false),
    ] {
        let (mut state, mut rx, ctx) = with_plugins(&["a"]);
        send(&mut state, &ctx, json!({ "action": "run", "pluginId": "a", "actionId": action, "confirm": confirm }));
        answer(&mut state, &ctx, Ok(catalog()));
        assert_eq!(waiting(&state).len(), usize::from(runs), "{action}");
        if runs {
            assert!(replies(&mut rx).is_empty());
            answer(&mut state, &ctx, Ok(json!([1])));
            let reply = replies(&mut rx).pop().expect("reply");
            assert_eq!(reply["data"], json!({ "pluginId": "a", "actionId": action, "output": [1] }));
        } else {
            let reply = replies(&mut rx).pop().expect("reply");
            assert_eq!((&reply["ok"], &reply["requiresConfirmation"]), (&json!(false), &json!(true)));
        }
    }
}

#[test]
fn a_preview_runs_nothing_even_when_confirmed() {
    let (mut state, mut rx, ctx) = with_plugins(&["a"]);
    let run = json!({ "action": "run", "pluginId": "a", "actionId": "notes.wipe", "confirm": true, "dryRun": true });
    send(&mut state, &ctx, run);
    answer(&mut state, &ctx, Ok(catalog()));
    assert!(waiting(&state).is_empty());
    let reply = replies(&mut rx).pop().expect("reply");
    assert_eq!((&reply["ok"], &reply["dryRun"]), (&json!(true), &json!(true)));
}

#[test]
fn errors_name_the_reason() {
    let (mut state, mut rx, ctx) = with_plugins(&["a"]);
    let run = json!({ "action": "run", "pluginId": "a", "actionId": "gone", "confirm": true });
    send(&mut state, &ctx, run.clone());
    answer(&mut state, &ctx, Ok(catalog()));
    send(&mut state, &ctx, json!({ "action": "describe", "pluginId": "a", "actionId": "notes.list" }));
    answer(&mut state, &ctx, Err("broken".into()));
    send(&mut state, &ctx, json!({ "action": "describe", "pluginId": "b", "actionId": "x" }));
    state.config.disabled_plugin_uis.insert("a".into());
    send(&mut state, &ctx, run.clone());
    state.config.experimental_aot_plugins = false;
    send(&mut state, &ctx, run);
    let messages: Vec<Value> = replies(&mut rx).into_iter().map(|reply| reply["message"].clone()).collect();
    assert_eq!(messages, [
        "The plugin has no such action. List its actions first.",
        "broken",
        "This plugin is not running in hexu.",
        "This plugin is not running in hexu.",
        "Compiled plugins are off in Settings.",
    ]);
}

#[test]
fn a_plugin_behind_a_page_of_hexu_ui_is_asked_too() {
    let (mut state, _rx, ctx) = with_plugins(&["paseo-alias"]);
    assert!(!state.lists_compiled("paseo-alias"));
    send(&mut state, &ctx, json!({ "action": "list" }));
    assert_eq!(waiting(&state).len(), 1);
}

#[test]
fn a_plugin_that_does_not_answer_holds_nothing_up() {
    let (mut state, mut rx, ctx) = with_plugins(&["new", "old"]);
    send(&mut state, &ctx, json!({ "action": "list" }));
    let (call, _) = waiting(&state).into_iter().find(|(_, id)| id == "new").unwrap();
    // Another plugin cannot answer in its place.
    state.answer_plugin_action(&ctx, "old", call, Ok(catalog()));
    assert_eq!(waiting(&state).len(), 2);
    state.answer_plugin_action(&ctx, "new", call, Ok(catalog()));
    state.finish_manager_plugin_actions(&ctx);
    assert!(replies(&mut rx).is_empty());
    state.manager.plugin_actions.requests[0].deadline = Instant::now();
    state.finish_manager_plugin_actions(&ctx);
    let reply = replies(&mut rx).pop().expect("reply");
    assert_eq!(reply["data"]["actions"].as_array().unwrap().len(), 3);
    assert_eq!(reply["data"]["didNotAnswer"], json!(["old"]));
}

#[test]
fn a_disconnect_forgets_what_waits() {
    let (mut state, _rx, ctx) = with_plugins(&["a"]);
    send(&mut state, &ctx, json!({ "action": "list" }));
    state.manager.disconnect();
    assert!(waiting(&state).is_empty());
}
