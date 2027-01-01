//! What the plugins offer the Manager. A plugin describes its actions itself, whichever SDK it was
//! written for, so nothing here knows a plugin or its server.

use super::*;
use crate::plugin_aot::PluginUiEvent;
use std::collections::BTreeMap;

const DESCRIBE_WAIT: Duration = Duration::from_secs(10);
/// Shorter than the Manager waits for this window.
const RUN_WAIT: Duration = Duration::from_secs(80);
const MOST_REQUESTS: usize = 16;

enum Work {
    /// The actions of all plugins that contain the text, without their input.
    List { query: String, found: Vec<Value> },
    Describe { action: String },
    /// Describes first, since only the plugin knows whether the action changes something.
    Check { action: String, input: Value, confirmed: bool, dry_run: bool },
    Run { action: String },
}

struct Request {
    id: String,
    work: Work,
    /// The plugins that have yet to answer, by the number of the call.
    waiting: BTreeMap<u64, String>,
    deadline: Instant,
}

#[derive(Default)]
pub struct PluginActions {
    requests: Vec<Request>,
}

fn text<'a>(p: &'a Value, key: &str) -> &'a str {
    p[key].as_str().unwrap_or_default().trim()
}

fn listed(plugin_id: &str, name: &str, answer: &Value, query: &str) -> Vec<Value> {
    let matches = |action: &Value| {
        let words = [plugin_id, name, text(action, "id"), text(action, "title"), text(action, "description")];
        query.split_whitespace().all(|part| words.iter().any(|word| word.to_lowercase().contains(part)))
    };
    let actions = answer["actions"].as_array().into_iter().flatten();
    actions
        .filter(|action| matches(action))
        .map(|action| {
            json!({
                "pluginId": plugin_id,
                "actionId": action["id"],
                "title": action["title"],
                "description": action["description"],
                "effect": action["effect"],
            })
        })
        .collect()
}

impl AppState {
    /// A plugin still runs when TPUI shows a page of its own instead, so it is asked too.
    fn offers_actions(&self, plugin_id: &str) -> bool {
        !self.config.disabled_plugin_uis.contains(plugin_id) && self.aot_plugins.output_for(plugin_id).is_some()
    }

    fn ask_plugin_action(&mut self, ctx: &egui::Context, plugin_id: &str, event: impl FnOnce(u64) -> PluginUiEvent) -> u64 {
        let call = self.manager.next_call();
        self.dispatch_aot_event(plugin_id, &event(call), ctx);
        call
    }

    /// `Null` when the answer comes later.
    pub(super) fn manager_plugin_actions(&mut self, ctx: &egui::Context, action: &str, p: &Value, request_id: &str) -> Result<Value, &'static str> {
        if !self.config.experimental_aot_plugins {
            return Err("Compiled plugins are off in Settings.");
        }
        if self.manager.plugin_actions.requests.len() >= MOST_REQUESTS {
            return Err("Too many plugin requests are waiting.");
        }
        let plugin_id = text(p, "pluginId").to_owned();
        let named = || Some(text(p, "actionId").to_owned()).filter(|id| !id.is_empty()).ok_or("Specify an actionId.");
        let work = match action {
            "list" => Work::List { query: text(p, "query").to_lowercase(), found: Vec::new() },
            "describe" => Work::Describe { action: named()? },
            "run" => Work::Check {
                action: named()?,
                input: p.get("input").cloned().unwrap_or_else(|| json!({})),
                confirmed: p["confirm"] == true,
                dry_run: p["dryRun"] == true,
            },
            _ => return Err("Unknown plugin request."),
        };
        let asked: Vec<String> = if plugin_id.is_empty() {
            if action != "list" {
                return Err("Specify a pluginId.");
            }
            let loaded = self.aot_plugins.loaded_outputs().map(|(id, _)| id.to_owned());
            loaded.filter(|id| self.offers_actions(id)).collect()
        } else if self.offers_actions(&plugin_id) {
            vec![plugin_id]
        } else {
            return Err("This plugin is not running in TPUI.");
        };
        if asked.is_empty() {
            return Ok(json!({ "actions": [] }));
        }
        let check = match &work {
            Work::Check { action, dry_run: false, .. } => Some(action.clone()),
            _ => None,
        };
        let waiting = asked
            .into_iter()
            .map(|id| (self.ask_plugin_action(ctx, &id, |call| PluginUiEvent::Describe { call, check: check.clone() }), id))
            .collect();
        let request = Request { id: request_id.to_owned(), work, waiting, deadline: Instant::now() + DESCRIBE_WAIT };
        self.manager.plugin_actions.requests.push(request);
        Ok(Value::Null)
    }

    /// Takes the answer of a plugin to `Describe` or `Act`.
    pub(crate) fn answer_plugin_action(&mut self, ctx: &egui::Context, plugin_id: &str, call: u64, answer: Result<Value, String>) {
        let requests = &mut self.manager.plugin_actions.requests;
        let Some(at) = requests.iter().position(|r| r.waiting.get(&call).is_some_and(|id| id == plugin_id)) else {
            return;
        };
        let mut request = requests.swap_remove(at);
        request.waiting.remove(&call);
        let name = self.plugin_name(plugin_id).to_owned();
        let answer = match answer {
            Ok(answer) => answer,
            Err(reason) => return self.surface_reply(&request.id, Err(&reason)),
        };
        let described = |id: &str| {
            let action = answer["actions"].as_array().into_iter().flatten().find(|action| action["id"] == id);
            action.cloned().ok_or("The plugin has no such action. List its actions first.")
        };
        match request.work {
            Work::List { query, mut found } => {
                found.extend(listed(plugin_id, &name, &answer, &query));
                request.work = Work::List { query, found };
                if request.waiting.is_empty() {
                    self.finish_plugin_list(request);
                } else {
                    self.manager.plugin_actions.requests.push(request);
                }
            }
            Work::Describe { action } => {
                self.surface_reply(&request.id, described(&action).map(|action| json!({ "pluginId": plugin_id, "action": action })));
            }
            Work::Check { action, input, confirmed, dry_run } => {
                let known = match described(&action) {
                    Ok(known) => known,
                    Err(reason) => return self.surface_reply(&request.id, Err(reason)),
                };
                let needs_confirmation = known["effect"] != "read" && !confirmed;
                if dry_run || needs_confirmation {
                    let verb = if dry_run { "Would run" } else { "Requires confirm: true to run" };
                    let reply = json!({
                        "ok": dry_run,
                        "dryRun": dry_run,
                        "requiresConfirmation": needs_confirmation,
                        "message": format!("{verb} {action} of {name}."),
                        "data": { "pluginId": plugin_id, "actionId": action, "effect": known["effect"], "input": input },
                    });
                    return self.send_surface_reply(&request.id, reply);
                }
                if !self.offers_actions(plugin_id) {
                    return self.surface_reply(&request.id, Err("The plugin is no longer available."));
                }
                if known["checkedCall"].as_u64() != Some(call) {
                    return self.surface_reply(&request.id, Err("Recompile the plugin to use checked Manager actions."));
                }
                let checked_call = call;
                let act = |call| PluginUiEvent::Act { id: action.clone(), input, call, checked_call };
                let call = self.ask_plugin_action(ctx, plugin_id, act);
                request.waiting.insert(call, plugin_id.to_owned());
                request.deadline = Instant::now() + RUN_WAIT;
                request.work = Work::Run { action };
                self.manager.plugin_actions.requests.push(request);
            }
            Work::Run { action } => {
                self.surface_reply(&request.id, Ok(json!({ "pluginId": plugin_id, "actionId": action, "output": answer })));
            }
        }
    }

    fn finish_plugin_list(&self, request: Request) {
        let Work::List { mut found, .. } = request.work else { return };
        found.sort_by_cached_key(|action| (text(action, "pluginId").to_owned(), text(action, "actionId").to_owned()));
        let silent: Vec<String> = request.waiting.into_values().collect();
        self.surface_reply(&request.id, Ok(json!({ "actions": found, "didNotAnswer": silent })));
    }

    /// Gives up on plugins that take too long, such as one compiled before it could describe itself.
    pub(super) fn finish_manager_plugin_actions(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let late = self.manager.plugin_actions.requests.extract_if(.., |r| r.deadline <= now).collect::<Vec<_>>();
        for request in late {
            match request.work {
                Work::List { .. } => self.finish_plugin_list(request),
                Work::Run { .. } => self.surface_reply(&request.id, Err("The plugin did not answer in time. Check the state before you try again.")),
                Work::Describe { .. } | Work::Check { .. } => self.surface_reply(&request.id, Err("The plugin did not answer. Nothing was run.")),
            }
        }
        if let Some(next) = self.manager.plugin_actions.requests.iter().map(|r| r.deadline).min() {
            ctx.request_repaint_after(next.saturating_duration_since(now));
        }
    }
}

#[cfg(test)]
mod tests;
