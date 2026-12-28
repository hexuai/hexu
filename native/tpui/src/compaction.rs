//! How full the context of a model was when it last compacted by itself, which the context bars
//! mark. Daemons do not report the limit, and it depends on the provider's settings, so it is
//! learned from the compactions of any agent with that model.

use crate::protocol::{AgentSnapshot, TimelineItem};
use crate::session::{recall, remember};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Compacted {
    tokens: u64,
    /// Unix seconds.
    at: i64,
}

fn key(agent: &AgentSnapshot) -> String {
    format!("compacted/{}/{}", agent.provider, agent.model.as_deref().unwrap_or_default())
}

/// The tokens in the context when the model of `agent` last compacted by itself.
pub fn last_point(agent: &AgentSnapshot) -> Option<u64> {
    recall::<Compacted>(&key(agent)).map(|last| last.tokens)
}

fn keep(agent: &AgentSnapshot, tokens: u64, timestamp: &str) {
    let Ok(at) = timestamp.parse::<jiff::Timestamp>().map(jiff::Timestamp::as_second) else {
        return;
    };
    let key = key(agent);
    if tokens > 0 && recall::<Compacted>(&key).is_none_or(|last| last.at <= at) {
        remember(&key, Compacted { tokens, at });
    }
}

/// Learns from an entry of the history, which has the tokens only if the provider reports them.
pub fn note_past(agent: &AgentSnapshot, item: &TimelineItem, timestamp: &str) {
    if let TimelineItem::Compaction { trigger, pre_tokens: Some(tokens), .. } = item
        && trigger.as_deref() == Some("auto")
    {
        keep(agent, *tokens, timestamp);
    }
}

/// The agents that are compacting, with the tokens in their context when they began.
#[derive(Default)]
pub struct Compacting(HashMap<String, u64>);

impl Compacting {
    /// Learns from an entry the agent just wrote. `asked` is whether the user's last message was
    /// the command to compact, for providers that do not say what started it.
    pub fn note(&mut self, agent: &AgentSnapshot, item: &TimelineItem, timestamp: &str, asked: bool) {
        let TimelineItem::Compaction { status, trigger, pre_tokens } = item else {
            return;
        };
        if status == "loading" {
            let used = agent.last_usage.as_ref().and_then(|usage| usage.context_window_used_tokens);
            if let Some(used) = used {
                self.0.insert(agent.id.clone(), used);
            }
            return;
        }
        // Usage may be that of the compacted context by now, so only what it was before counts.
        let before = self.0.remove(&agent.id);
        let is_manual = trigger.as_ref().map_or(asked, |trigger| trigger == "manual");
        if let Some(tokens) = pre_tokens.or(before)
            && !is_manual
        {
            keep(agent, tokens, timestamp);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::AgentUsage;
    use serde_json::json;

    fn agent(id: &str, provider: &str, model: &str, used: u64) -> AgentSnapshot {
        AgentSnapshot {
            id: id.to_owned(),
            provider: provider.to_owned(),
            model: Some(model.to_owned()),
            last_usage: Some(AgentUsage {
                context_window_used_tokens: Some(used),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn compaction(fields: serde_json::Value) -> TimelineItem {
        let mut item = json!({"type": "compaction", "status": "completed"});
        item.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        serde_json::from_value(item).unwrap()
    }

    #[test]
    fn reported_tokens_apply_to_every_agent_of_the_model_and_the_newest_count() {
        let one = agent("one", "claude", "opus", 0);
        let auto = |tokens| compaction(json!({"trigger": "auto", "preTokens": tokens}));
        note_past(&one, &auto(367_000), "2026-12-28T10:00:00Z");
        note_past(&one, &auto(150_000), "2026-12-01T10:00:00Z");
        note_past(&one, &compaction(json!({"trigger": "manual", "preTokens": 9})), "2026-12-29T10:00:00Z");
        assert_eq!(last_point(&agent("two", "claude", "opus", 0)), Some(367_000));
        assert_eq!(last_point(&agent("two", "claude", "haiku", 0)), None);
        assert_eq!(last_point(&agent("two", "pi", "opus", 0)), None);
    }

    #[test]
    fn without_reported_tokens_the_usage_before_the_compaction_counts() {
        let mut compacting = Compacting::default();
        let loading = compaction(json!({"status": "loading"}));
        let done = compaction(json!({}));
        let at = "2026-12-28T10:00:00Z";
        for provider in ["codex", "opencode", "pi"] {
            compacting.note(&agent("a", provider, "m", 240_000), &loading, at, false);
            compacting.note(&agent("a", provider, "m", 20_000), &done, at, false);
            assert_eq!(last_point(&agent("b", provider, "m", 0)), Some(240_000));
        }
        // Its start was not seen, so what the context held is unknown.
        compacting.note(&agent("a", "acp", "m", 20_000), &done, at, false);
        assert_eq!(last_point(&agent("a", "acp", "m", 0)), None);
    }

    #[test]
    fn a_compaction_the_user_asked_for_is_not_the_limit() {
        let mut compacting = Compacting::default();
        let at = "2026-12-28T10:00:00Z";
        let loading = compaction(json!({"status": "loading"}));
        let who = agent("a", "opencode", "asked", 50_000);
        compacting.note(&who, &loading, at, true);
        compacting.note(&who, &compaction(json!({})), at, true);
        compacting.note(&who, &loading, at, false);
        compacting.note(&who, &compaction(json!({"trigger": "manual"})), at, false);
        assert_eq!(last_point(&who), None);
        // What the provider says outranks the last message.
        compacting.note(&who, &loading, at, true);
        compacting.note(&who, &compaction(json!({"trigger": "auto"})), at, true);
        assert_eq!(last_point(&who), Some(50_000));
    }
}
