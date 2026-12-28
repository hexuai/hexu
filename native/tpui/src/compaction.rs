//! How full the context of a model gets before it compacts by itself, which the context bars mark.
//! Daemons do not report the limit, and it depends on the provider's settings, so it is learned from
//! the compactions of any agent with that model. Until then it is the provider's default.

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

fn used(agent: &AgentSnapshot) -> Option<u64> {
    agent.last_usage.as_ref()?.context_window_used_tokens
}

fn window(agent: &AgentSnapshot) -> Option<u64> {
    agent.last_usage.as_ref()?.context_window_max_tokens
}

/// Where in the context window of an agent its model compacts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Point {
    /// The tokens in the context when it last did.
    Seen(u64),
    /// The provider's default.
    Default(u64),
}

impl Point {
    pub fn tokens(self) -> u64 {
        match self {
            Self::Seen(tokens) | Self::Default(tokens) => tokens,
        }
    }
}

/// Where the model of `agent` compacts by itself, unless that is outside its context window.
pub fn point(agent: &AgentSnapshot) -> Option<Point> {
    let window = window(agent)?;
    recall::<Compacted>(&key(agent))
        .map(|last| Point::Seen(last.tokens))
        .or_else(|| default_tokens(&agent.provider, window).map(Point::Default))
        .filter(|point| point.tokens() <= window)
}

/// The limit a provider starts with. Claude's depends on the model and the account, so it has none.
fn default_tokens(provider: &str, window: u64) -> Option<u64> {
    let reserve = match provider {
        // It compacts at 90% of the window and reports 95% of it.
        "codex" => window / 19,
        "grok" => window * 15 / 100,
        "opencode" => (window * 15 / 100).max(16_000),
        "omp" => (window * 15 / 100).max(16_384),
        "pi" => 16_384,
        _ => return None,
    };
    window.checked_sub(reserve)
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

/// The context use an agent last reported.
struct Reported {
    used: u64,
    /// When the user's last message was sent.
    message: Option<String>,
    /// Whether the context has grown since that message.
    has_grown: bool,
}

/// What is known of the agents that may compact.
#[derive(Default)]
pub struct Compacting {
    /// The tokens in the context of those that are compacting when they began.
    started: HashMap<String, u64>,
    reported: HashMap<String, Reported>,
}

impl Compacting {
    /// Learns from the context use of any agent, open or not. Many providers do not say that they
    /// compact, but the context then drops to less than half in the middle of a run. When the user
    /// asks for it, or clears the context, it drops without having grown since the message.
    pub fn observe(&mut self, agent: &AgentSnapshot) {
        let Some(used) = used(agent).filter(|used| *used > 0) else {
            return;
        };
        let Some(last) = self.reported.get_mut(&agent.id) else {
            let message = agent.last_user_message_at.clone();
            self.reported.insert(agent.id.clone(), Reported { used, message, has_grown: false });
            return;
        };
        if last.message != agent.last_user_message_at {
            last.message.clone_from(&agent.last_user_message_at);
            last.has_grown = false;
        }
        let before = std::mem::replace(&mut last.used, used);
        if used > before {
            last.has_grown = true;
        } else if used < before / 2 {
            let is_full = window(agent).is_some_and(|window| before >= window / 5);
            if std::mem::take(&mut last.has_grown) && is_full && agent.is_running() {
                keep(agent, before, agent.updated_at.as_deref().unwrap_or_default());
            }
        }
    }

    /// Learns from an entry the agent just wrote. `asked` is whether the user's last message was
    /// the command to compact, for providers that do not say what started it.
    pub fn note(&mut self, agent: &AgentSnapshot, item: &TimelineItem, timestamp: &str, asked: bool) {
        let TimelineItem::Compaction { status, trigger, pre_tokens } = item else {
            return;
        };
        if status == "loading" {
            if let Some(used) = used(agent) {
                self.started.insert(agent.id.clone(), used);
            }
            return;
        }
        // Usage may be that of the compacted context by now, so only what it was before counts.
        let before = self.started.remove(&agent.id);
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
                context_window_max_tokens: Some(1_000_000),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn seen(agent: &AgentSnapshot) -> Option<u64> {
        match point(agent) {
            Some(Point::Seen(tokens)) => Some(tokens),
            _ => None,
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
        assert_eq!(seen(&agent("two", "claude", "opus", 0)), Some(367_000));
        assert_eq!(seen(&agent("two", "claude", "haiku", 0)), None);
        assert_eq!(seen(&agent("two", "pi", "opus", 0)), None);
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
            assert_eq!(seen(&agent("b", provider, "m", 0)), Some(240_000));
        }
        // Its start was not seen, so what the context held is unknown.
        compacting.note(&agent("a", "acp", "m", 20_000), &done, at, false);
        assert_eq!(seen(&agent("a", "acp", "m", 0)), None);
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
        assert_eq!(seen(&who), None);
        // What the provider says outranks the last message.
        compacting.note(&who, &loading, at, true);
        compacting.note(&who, &compaction(json!({"trigger": "auto"})), at, true);
        assert_eq!(seen(&who), Some(50_000));
    }

    /// Reports each context use in turn. A new `message` is one the user sent before it.
    fn report(provider: &str, status: &str, uses: &[(u64, &str)]) -> Option<u64> {
        let mut compacting = Compacting::default();
        for (used, message) in uses {
            let mut agent = agent("a", provider, "m", *used);
            agent.status = status.to_owned();
            agent.last_user_message_at = Some((*message).to_owned());
            agent.updated_at = Some("2026-12-28T10:00:00Z".to_owned());
            compacting.observe(&agent);
        }
        seen(&agent("other", provider, "m", 0))
    }

    #[test]
    fn a_drop_in_the_middle_of_a_run_is_a_compaction_with_any_provider() {
        for provider in ["grok", "antigravity", "cursor", "copilot", "codex-work"] {
            let uses = [(300_000, "1"), (610_000, "1"), (850_000, "1"), (90_000, "1")];
            assert_eq!(report(provider, "running", &uses), Some(850_000), "{provider}");
        }
    }

    #[test]
    fn other_drops_are_not_compactions() {
        // The user sent `/compact` or `/clear`.
        assert_eq!(report("p1", "running", &[(1, "1"), (850_000, "1"), (90_000, "2")]), None);
        // It is not that much less.
        assert_eq!(report("p2", "running", &[(1, "1"), (850_000, "1"), (500_000, "1")]), None);
        // The context was nearly empty.
        assert_eq!(report("p3", "running", &[(1, "1"), (90_000, "1"), (9_000, "1")]), None);
        // Going back to an earlier message.
        assert_eq!(report("p4", "idle", &[(1, "1"), (850_000, "1"), (90_000, "1")]), None);
    }

    #[test]
    fn the_default_of_the_provider_stands_in_until_a_compaction_is_seen() {
        let limit = |provider, window| default_tokens(provider, window);
        // 90% of 272,000, of which Codex reports 258,400.
        assert_eq!(limit("codex", 258_400), Some(244_800));
        assert_eq!(limit("grok", 1_000_000), Some(850_000));
        assert_eq!(limit("opencode", 200_000), Some(170_000));
        assert_eq!(limit("opencode", 64_000), Some(48_000));
        assert_eq!(limit("omp", 200_000), Some(170_000));
        assert_eq!(limit("pi", 200_000), Some(183_616));
        assert_eq!(limit("pi", 8_000), None);
        assert_eq!(limit("claude", 200_000), None);

        let grok = agent("a", "grok", "new", 0);
        assert_eq!(point(&grok), Some(Point::Default(850_000)));
        keep(&grok, 700_000, "2026-12-28T10:00:00Z");
        assert_eq!(point(&grok), Some(Point::Seen(700_000)));
        keep(&grok, 1_200_000, "2026-12-28T11:00:00Z");
        assert_eq!(point(&grok), None);
    }
}
