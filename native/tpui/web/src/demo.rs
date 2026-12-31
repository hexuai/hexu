//! A stand-in for the Paseo server that runs inside the page, for visitors without a server.
//!
//! [`DemoServer`] takes the frames that the client would send over its WebSocket and queues the
//! frames that a daemon would answer with. Its agents follow fixed scripts and nothing leaves the
//! browser.

use crate::transport::TransportEvent;
use serde_json::{Value, json};
use std::collections::VecDeque;

/// The agent that is open and at work when the demo starts.
pub const FIRST_AGENT: &str = "demo-checkout-total";

/// Sample file shown in the right-side Explorer panel during `?demo`.
#[derive(Clone, Copy, Debug)]
pub struct DemoFile {
    pub path: &'static str,
    pub language: &'static str,
    pub content: &'static str,
}

/// Sample unified diff shown in the right-side Changes tab during `?demo`.
#[derive(Clone, Copy, Debug)]
pub struct DemoDiff {
    pub path: &'static str,
    pub dir: &'static str,
    pub added: usize,
    pub removed: usize,
    pub start_old: usize,
    pub start_new: usize,
    pub lines: &'static [&'static str],
}

pub fn demo_files_for_workspace(workspace_id: Option<&str>) -> &'static [DemoFile] {
    match workspace_id {
        Some("shipping") => SHIPPING_FILES,
        _ => CHECKOUT_FILES,
    }
}

pub fn demo_diffs_for_workspace(workspace_id: Option<&str>) -> &'static [DemoDiff] {
    match workspace_id {
        Some("shipping") => SHIPPING_DIFFS,
        _ => CHECKOUT_DIFFS,
    }
}

const CHECKOUT_FILES: &[DemoFile] = &[
    DemoFile {
        path: "src/total.ts",
        language: "ts",
        content: "export interface Item {\n  sku: string;\n  cents: number;\n  quantity: number;\n}\n\nexport function total(items: Item[], discount: number): number {\n  const sum = items.reduce((acc, item) => acc + item.cents * item.quantity, 0);\n  return Math.round(sum * (1 - discount));\n}\n",
    },
    DemoFile {
        path: "src/cart.ts",
        language: "ts",
        content: "import { total, type Item } from \"./total\";\nimport { shippingCost } from \"./shipping\";\n\nexport interface Cart {\n  items: Item[];\n  discount: number;\n}\n\nexport function summary(cart: Cart) {\n  const subtotal = total(cart.items, cart.discount);\n  return { subtotal, shipping: shippingCost(subtotal) };\n}\n",
    },
    DemoFile {
        path: "src/errors.ts",
        language: "ts",
        content: "export function cardErrorMessage(code: number): string {\n  switch (code) {\n    case 402:\n      return \"Your bank declined this card. Try another card or call your bank.\";\n    case 429:\n      return \"Too many payment attempts. Wait a minute and try again.\";\n    default:\n      return \"We could not charge this card. Check the number and expiry date.\";\n  }\n}\n",
    },
    DemoFile {
        path: "src/total.test.ts",
        language: "ts",
        content: "import { expect, test } from \"bun:test\";\nimport { total } from \"./total\";\n\ntest(\"keeps the cents of a discounted cart\", () => {\n  const items = [\n    { sku: \"mug\", cents: 338, quantity: 1 },\n    { sku: \"cup\", cents: 338, quantity: 1 },\n    { sku: \"lid\", cents: 338, quantity: 1 },\n  ];\n  expect(total(items, 0.15)).toBe(862);\n});\n",
    },
];

const SHIPPING_FILES: &[DemoFile] = &[
    DemoFile {
        path: "src/shipping.ts",
        language: "ts",
        content: "export const FREE_SHIPPING_THRESHOLD = 50_00;\n\nexport function shippingCost(subtotalCents: number): number {\n  return subtotalCents >= FREE_SHIPPING_THRESHOLD ? 0 : 490;\n}\n",
    },
    DemoFile {
        path: "src/labels.ts",
        language: "ts",
        content: "export function printLabelUrl(orderId: string): string {\n  return `/api/orders/${encodeURIComponent(orderId)}/label.pdf`;\n}\n",
    },
    DemoFile {
        path: "src/shipping.test.ts",
        language: "ts",
        content: "import { expect, test } from \"bun:test\";\nimport { shippingCost } from \"./shipping\";\n\ntest(\"ships free from 50\", () => {\n  expect(shippingCost(4999)).toBe(490);\n  expect(shippingCost(5000)).toBe(0);\n});\n",
    },
];

const CHECKOUT_DIFFS: &[DemoDiff] = &[
    DemoDiff {
        path: "total.ts",
        dir: "src",
        added: 2,
        removed: 4,
        start_old: 7,
        start_new: 7,
        lines: &[
            " export function total(items: Item[], discount: number) {",
            "-  return items.reduce(",
            "-    (sum, item) => sum + Math.round(item.cents * (1 - discount)),",
            "-    0,",
            "-  );",
            "+  const sum = items.reduce((sum, item) => sum + item.cents, 0);",
            "+  return Math.round(sum * (1 - discount));",
            " }",
        ],
    },
    DemoDiff {
        path: "total.test.ts",
        dir: "src",
        added: 4,
        removed: 0,
        start_old: 12,
        start_new: 12,
        lines: &[
            "+test(\"keeps the cents of a discounted cart\", () => {",
            "+  const items = [338, 338, 338].map((cents) => ({ cents }));",
            "+  expect(total(items, 0.15)).toBe(862);",
            "+});",
        ],
    },
];

const SHIPPING_DIFFS: &[DemoDiff] = &[
    DemoDiff {
        path: "shipping.ts",
        dir: "src",
        added: 1,
        removed: 1,
        start_old: 3,
        start_new: 3,
        lines: &[
            " export function shippingCost(total: number) {",
            "-  return total > 50 ? 0 : 4.90;",
            "+  return total >= 50 ? 0 : 4.90;",
            " }",
        ],
    },
    DemoDiff {
        path: "shipping.test.ts",
        dir: "src",
        added: 3,
        removed: 0,
        start_old: 9,
        start_new: 9,
        lines: &[
            "+test(\"ships free from 50\", () => {",
            "+  expect(shippingCost(50)).toBe(0);",
            "+});",
        ],
    },
];

const EPOCH: &str = "demo";
/// Seconds between two words of a streamed reply.
const WORD_SECS: f64 = 0.028;

enum Step {
    Think(&'static str),
    Say(&'static str),
    Tool(&'static Tool),
    /// Waits for the visitor, then continues with one of the two scripts. Always the last step.
    Ask(&'static Ask),
}

struct Tool {
    name: &'static str,
    /// The field of the tool call's `detail` that holds `target`.
    field: &'static str,
    target: &'static str,
    output: &'static str,
    secs: f64,
}

struct Ask {
    title: &'static str,
    command: &'static str,
    allow: &'static [Step],
    deny: &'static [Step],
}

const RUN_TOTAL_TESTS: Tool = Tool {
    name: "Bash",
    field: "command",
    target: "bun test total",
    output: "src/total.test.ts:\n(pass) adds the items\n(pass) takes 15% off the sum\n(pass) keeps the cents of a discounted cart\n\n 3 pass\n 0 fail\nRan 3 tests across 1 file.",
    secs: 1.4,
};

const RUN_SHIPPING_TESTS: Tool = Tool {
    name: "Bash",
    field: "command",
    target: "bun test shipping",
    output: "src/shipping.test.ts:\n(pass) charges 4.90 below 50\n(pass) ships free from 50\n(pass) ships free above 50\n\n 3 pass\n 0 fail\nRan 3 tests across 1 file.",
    secs: 1.4,
};

const OPENING: &[Step] = &[
    Step::Think("A cent goes missing only with a discount, so the rounding is the first place to look."),
    Step::Say("I'll inspect `src/total.ts` to see how discounts and rounding are applied."),
    Step::Tool(&Tool {
        name: "Read",
        field: "filePath",
        target: "src/total.ts",
        output: "export function total(items: Item[], discount: number) {\n  return items.reduce(\n    (sum, item) => sum + Math.round(item.cents * (1 - discount)),\n    0,\n  );\n}",
        secs: 0.8,
    }),
    Step::Say(
        "Found it. Every item is rounded **after** the discount, so truncation error accumulates across line items.\n\n```ts\nexport function total(items: Item[], discount: number) {\n  const sum = items.reduce((acc, item) => acc + item.cents, 0);\n  return Math.round(sum * (1 - discount));\n}\n```\n\n| Scenario | Before | After |\n| --- | --- | --- |\n| 3 × $3.38 (15% off) | $8.61 | $8.62 |\n| Receipt total | $8.62 | $8.62 |\n\nI'll sum all items first and round once in `src/total.ts`.",
    ),
    Step::Tool(&Tool {
        name: "Edit",
        field: "filePath",
        target: "src/total.ts",
        output: "-  return items.reduce(\n-    (sum, item) => sum + Math.round(item.cents * (1 - discount)),\n-    0,\n-  );\n+  const sum = items.reduce((sum, item) => sum + item.cents, 0);\n+  return Math.round(sum * (1 - discount));",
        secs: 0.9,
    }),
    Step::Ask(&Ask {
        title: "Run the checkout tests",
        command: "bun test total",
        allow: &[
            Step::Tool(&RUN_TOTAL_TESTS),
            Step::Say(
                "All three tests pass, and the cart and the receipt now agree. The change is in `src/total.ts`.",
            ),
        ],
        deny: &[Step::Say(
            "I didn't run the tests. The change is in `src/total.ts`, and nothing has checked it yet.",
        )],
    }),
];

const SHIPPING_ASK: Ask = Ask {
    title: "Run the shipping tests",
    command: "bun test shipping",
    allow: &[
        Step::Tool(&RUN_SHIPPING_TESTS),
        Step::Say("All three pass. An order of exactly **50** now ships free."),
    ],
    deny: &[Step::Say(
        "I didn't run them. The new limit is in `src/shipping.ts`, and nothing has checked it yet.",
    )],
};

/// Replies to what a visitor types, used in turn by each agent.
const REPLIES: &[&[Step]] = &[
    &[
        Step::Say(
            "This is a local demo, so replies follow a script and nothing leaves your browser. In TurboPaseo connected to a daemon, your own agent streams live here.",
        ),
        Step::Tool(&Tool {
            name: "Grep",
            field: "pattern",
            target: "shippingCost",
            output: "src/shipping.ts:4\nsrc/cart.ts:21\nsrc/shipping.test.ts:7",
            secs: 0.7,
        }),
        Step::Say("Three files reference `shippingCost`. I'd like to run their tests before editing."),
        Step::Ask(&Ask {
            title: "Run the shipping tests",
            command: "bun test shipping",
            allow: &[
                Step::Tool(&RUN_SHIPPING_TESTS),
                Step::Say("They pass, so it's safe to start. Send another message to see a different reply."),
            ],
            deny: &[Step::Say(
                "Understood, I won't run them. An agent waits for your answer before running anything that needs approval.",
            )],
        }),
    ],
    &[
        Step::Think("The cart asks for the shipping cost on every key press, although only the total matters."),
        Step::Tool(&Tool {
            name: "Read",
            field: "filePath",
            target: "src/cart.ts",
            output: "export function summary(cart: Cart) {\n  const sum = total(cart.items, cart.discount);\n  return { sum, shipping: shippingCost(sum) };\n}",
            secs: 0.7,
        }),
        Step::Say(
            "This reply is scripted too. While an agent works you can switch tabs, inspect **Files** and **Changes** in the right rail, start a new agent with **+**, or press **Stop**.",
        ),
    ],
];

/// One thing that happens to an agent after a delay.
enum Beat {
    Item(Value),
    Ask(&'static Ask),
}

struct DemoAgent {
    id: String,
    workspace_id: Option<String>,
    cwd: String,
    provider: String,
    model: Option<&'static str>,
    title: String,
    updated: u32,
    history: Vec<Value>,
    /// Number of the last timeline event sent for this agent.
    seq: u64,
    beats: VecDeque<(f64, Beat)>,
    /// When the first of `beats` happens. `None` until the first poll after the turn started.
    due: Option<f64>,
    waiting: Option<(String, &'static Ask)>,
    /// Messages sent while a turn was running, each of which gets its own turn.
    queued: usize,
    replies: usize,
}

impl DemoAgent {
    fn is_busy(&self) -> bool {
        !self.beats.is_empty() || self.waiting.is_some()
    }

    fn snapshot(&self) -> Value {
        let permissions: Vec<Value> = self
            .waiting
            .iter()
            .map(|(id, ask)| {
                json!({
                    "id": id,
                    "provider": self.provider,
                    "name": "Bash",
                    "kind": "tool",
                    "title": ask.title,
                    "description": ask.command,
                    "actions": [
                        { "id": "allow", "label": "Allow", "behavior": "allow", "variant": "primary" },
                        { "id": "deny", "label": "Deny", "behavior": "deny" },
                    ],
                })
            })
            .collect();
        json!({
            "id": self.id,
            "provider": self.provider,
            "cwd": self.cwd,
            "workspaceId": self.workspace_id,
            "model": self.model,
            "title": self.title,
            "status": if self.is_busy() { "running" } else { "idle" },
            "updatedAt": format!("2026-01-01T{:02}:{:02}:{:02}Z", 9 + self.updated / 3600 % 15, self.updated / 60 % 60, self.updated % 60),
            "pendingPermissions": permissions,
        })
    }

    /// Adds an item to the history, joining it to the message or tool call it continues.
    fn record(&mut self, item: &Value) {
        self.seq += 1;
        let key = match item["type"].as_str() {
            Some("assistant_message") => "messageId",
            Some("tool_call") => "callId",
            _ => return self.history.push(item.clone()),
        };
        match self.history.iter_mut().rev().find(|old| old[key] == item[key]) {
            Some(old) if key == "messageId" => {
                let text = format!(
                    "{}{}",
                    old["text"].as_str().unwrap_or_default(),
                    item["text"].as_str().unwrap_or_default()
                );
                old["text"] = json!(text);
            }
            Some(old) => *old = item.clone(),
            None => self.history.push(item.clone()),
        }
    }

    fn play(&mut self, script: &'static [Step]) {
        for (index, step) in script.iter().enumerate() {
            let id = format!("{}-{}-{index}", self.id, self.seq);
            match step {
                Step::Think(text) => {
                    self.beats
                        .push_back((0.45, Beat::Item(json!({ "type": "reasoning", "text": text }))));
                }
                Step::Say(text) => {
                    for (word, part) in text.split_inclusive(' ').enumerate() {
                        let wait = if word == 0 { 0.4 } else { WORD_SECS };
                        self.beats.push_back((
                            wait,
                            Beat::Item(json!({ "type": "assistant_message", "messageId": id, "text": part })),
                        ));
                    }
                }
                Step::Tool(tool) => {
                    self.beats.push_back((0.35, Beat::Item(tool.call(&id, "running"))));
                    self.beats.push_back((tool.secs, Beat::Item(tool.call(&id, "completed"))));
                }
                Step::Ask(ask) => self.beats.push_back((0.45, Beat::Ask(ask))),
            }
        }
    }

    fn play_reply(&mut self) {
        self.play(REPLIES[self.replies % REPLIES.len()]);
        self.replies += 1;
    }
}

impl Tool {
    fn call(&self, id: &str, status: &str) -> Value {
        let mut detail = json!({ "kind": self.name.to_ascii_lowercase() });
        detail[self.field] = json!(self.target);
        if status == "completed" {
            detail["output"] = json!(self.output);
        }
        json!({ "type": "tool_call", "callId": id, "name": self.name, "status": status, "detail": detail })
    }
}

/// The simulated server. It opens no connection and has no clock: the caller passes the time.
pub struct DemoServer {
    agents: Vec<DemoAgent>,
    outbox: Vec<TransportEvent>,
    /// Counts changes, so that the agent changed last sorts first.
    changes: u32,
}

impl Default for DemoServer {
    fn default() -> Self {
        let mut server = Self {
            agents: Vec::new(),
            outbox: Vec::new(),
            changes: 0,
        };
        for (id, workspace, provider, model, title, history) in [
            (
                "demo-shipping-labels",
                "shipping",
                "codex",
                "gpt-5",
                "Print shipping labels",
                vec![
                    user("Add a button that prints the label of an order."),
                    said("The order page now includes a **Print label** action that opens `/api/orders/:id/label.pdf` in a new tab."),
                ],
            ),
            (
                "demo-free-shipping",
                "shipping",
                "claude",
                "sonnet",
                "Free shipping from 50",
                vec![
                    user("Orders of exactly 50 should ship free as well."),
                    said("The threshold check used `>` instead of `>=`. I updated `src/shipping.ts` and added a boundary test for `50`."),
                ],
            ),
            (
                "demo-checkout-copy",
                "checkout",
                "opencode",
                "glm-4.6",
                "Clearer card errors",
                vec![
                    user("\"Error 402\" tells customers nothing. Write messages they can act on."),
                    said("Updated `src/errors.ts` so every payment failure suggests a concrete next step:\n\n- `402` — *Your bank declined this card. Try another card or call your bank.*\n- `429` — *Too many payment attempts. Wait a minute and try again.*"),
                ],
            ),
            (
                FIRST_AGENT,
                "checkout",
                "claude",
                "sonnet",
                "Fix the checkout total",
                vec![user(
                    "With a discount, the total in the cart is one cent less than on the receipt. Find out why and fix it.",
                )],
            ),
        ] {
            let index = server.add_agent(
                id.to_owned(),
                Some(workspace.to_owned()),
                format!("/home/demo/shop-{workspace}"),
                provider.to_owned(),
                title.to_owned(),
            );
            let agent = &mut server.agents[index];
            agent.model = Some(model);
            for item in history {
                agent.record(&item);
            }
            if id == FIRST_AGENT {
                agent.play(OPENING);
            }
            if id == "demo-free-shipping" {
                agent.waiting = Some((format!("{id}-ask"), &SHIPPING_ASK));
            }
        }
        server
    }
}

fn user(text: &str) -> Value {
    json!({ "type": "user_message", "text": text })
}

fn said(text: &str) -> Value {
    json!({ "type": "assistant_message", "messageId": "history", "text": text })
}

impl DemoServer {
    pub fn connect(&mut self) {
        self.outbox = vec![TransportEvent::Open];
    }

    /// Returns what the server sends up to `now`, in seconds on any steady clock.
    pub fn poll(&mut self, now: f64) -> Vec<TransportEvent> {
        for index in 0..self.agents.len() {
            let agent = &mut self.agents[index];
            let Some((wait, _)) = agent.beats.front() else {
                continue;
            };
            let due = *agent.due.get_or_insert(now + wait);
            if due > now {
                continue;
            }
            // The next wait starts now, so a page that was hidden carries on at normal speed.
            let beat = agent.beats.pop_front();
            agent.due = agent.beats.front().map(|(wait, _)| now + wait);
            match beat {
                Some((_, Beat::Item(item))) => self.emit(index, &item),
                Some((_, Beat::Ask(ask))) => {
                    let id = format!("{}-ask-{}", agent.id, agent.seq);
                    agent.waiting = Some((id, ask));
                    self.announce(index);
                }
                None => {}
            }
            self.finish_if_done(index);
        }
        std::mem::take(&mut self.outbox)
    }

    /// Seconds from `now` until [`Self::poll`] has something new, or `None` while all agents rest.
    pub fn next_in(&self, now: f64) -> Option<f64> {
        if !self.outbox.is_empty() {
            return Some(0.0);
        }
        self.agents
            .iter()
            .filter(|agent| !agent.beats.is_empty())
            .map(|agent| agent.due.map_or(0.0, |due| (due - now).max(0.0)))
            .min_by(f64::total_cmp)
    }

    /// Handles one frame from the client.
    pub fn receive(&mut self, raw: &str) {
        let Ok(frame) = serde_json::from_str::<Value>(raw) else {
            return;
        };
        if frame["type"] == "hello" {
            self.reply(
                "status",
                json!({ "status": "server_info", "serverId": "demo", "hostname": "Sample shop" }),
            );
            return;
        }
        let message = &frame["message"];
        let request = &message["requestId"];
        let agent = message["agentId"]
            .as_str()
            .and_then(|id| self.agents.iter().position(|agent| agent.id == id));
        match message["type"].as_str().unwrap_or_default() {
            "fetch_workspaces_request" => {
                let entries: Vec<Value> = [("checkout", "fix/cart-total"), ("shipping", "feat/free-shipping")]
                    .iter()
                    .map(|(name, branch)| {
                        json!({
                            "id": name,
                            "name": name,
                            "projectDisplayName": "shop",
                            "workspaceDirectory": format!("/home/demo/shop-{name}"),
                            "branch": branch,
                        })
                    })
                    .collect();
                self.reply(
                    "fetch_workspaces_response",
                    json!({ "requestId": request, "entries": entries }),
                );
            }
            "fetch_agents_request" => {
                let entries: Vec<Value> = self
                    .agents
                    .iter()
                    .map(|agent| json!({ "agent": agent.snapshot() }))
                    .collect();
                self.reply(
                    "fetch_agents_response",
                    json!({ "requestId": request, "entries": entries }),
                );
            }
            "get_providers_snapshot_request" => self.reply(
                "get_providers_snapshot_response",
                json!({ "requestId": request, "entries": [
                    { "provider": "claude", "label": "Claude", "status": "ready" },
                    { "provider": "codex", "label": "Codex", "status": "ready" },
                    { "provider": "opencode", "label": "OpenCode", "status": "ready" },
                ] }),
            ),
            "fetch_agent_timeline_request" => {
                let mut payload = json!({ "requestId": request, "agentId": message["agentId"] });
                if let Some(index) = agent {
                    let agent = &self.agents[index];
                    // The whole history fits on one page, so there is never an older one.
                    let entries: Vec<Value> = agent
                        .history
                        .iter()
                        .filter(|_| message["direction"] != "before")
                        .map(|item| json!({ "item": item }))
                        .collect();
                    payload["entries"] = json!(entries);
                    payload["hasOlder"] = json!(false);
                    payload["endCursor"] = json!({ "epoch": EPOCH, "seq": agent.seq });
                } else {
                    payload["error"] = json!("This agent is not part of the demo.");
                }
                self.reply("fetch_agent_timeline_response", payload);
            }
            "send_agent_message_request" => {
                let Some(index) = agent else {
                    self.reply(
                        "send_agent_message_response",
                        json!({ "requestId": request, "accepted": false, "error": "This agent is not part of the demo." }),
                    );
                    return;
                };
                self.reply(
                    "send_agent_message_response",
                    json!({ "requestId": request, "accepted": true }),
                );
                self.emit(index, &user(message["text"].as_str().unwrap_or_default()));
                self.agents[index].queued += 1;
                self.start_next_turn(index);
                self.announce(index);
            }
            "cancel_agent_request" => {
                self.reply(
                    "cancel_agent_response",
                    json!({ "requestId": request, "accepted": true }),
                );
                if let Some(index) = agent {
                    self.stop(index);
                }
            }
            "agent_permission_response" => {
                let Some(index) = agent else { return };
                let agent = &mut self.agents[index];
                let Some((_, ask)) = agent
                    .waiting
                    .take_if(|(id, _)| *request == id.as_str())
                else {
                    return;
                };
                let allowed = message["response"]["behavior"] == "allow";
                agent.play(if allowed { ask.allow } else { ask.deny });
                self.announce(index);
            }
            "agent.create.request" => {
                let config = &message["config"];
                let prompt = message["initialPrompt"].as_str().unwrap_or_default().trim();
                let title = config["title"]
                    .as_str()
                    .filter(|title| !title.trim().is_empty())
                    .map_or_else(|| prompt.chars().take(40).collect(), ToOwned::to_owned);
                let index = self.add_agent(
                    format!("demo-new-{}", self.agents.len()),
                    message["workspaceId"].as_str().map(ToOwned::to_owned),
                    config["cwd"].as_str().unwrap_or_default().to_owned(),
                    config["provider"].as_str().unwrap_or_default().to_owned(),
                    if title.is_empty() { "New agent".to_owned() } else { title },
                );
                let agent = &mut self.agents[index];
                if !prompt.is_empty() {
                    agent.record(&user(prompt));
                    agent.play_reply();
                }
                let snapshot = agent.snapshot();
                self.reply(
                    "agent.create.response",
                    json!({ "requestId": request, "agent": snapshot }),
                );
            }
            // Subscriptions, pings and read marks need no answer.
            _ => {}
        }
    }

    fn add_agent(
        &mut self,
        id: String,
        workspace_id: Option<String>,
        cwd: String,
        provider: String,
        title: String,
    ) -> usize {
        self.changes += 1;
        self.agents.push(DemoAgent {
            id,
            workspace_id,
            cwd,
            provider,
            model: None,
            title,
            updated: self.changes,
            history: Vec::new(),
            seq: 0,
            beats: VecDeque::new(),
            due: None,
            waiting: None,
            queued: 0,
            replies: 0,
        });
        self.agents.len() - 1
    }

    fn start_next_turn(&mut self, index: usize) {
        let agent = &mut self.agents[index];
        if !agent.is_busy() && agent.queued > 0 {
            agent.queued -= 1;
            agent.due = None;
            agent.play_reply();
        }
    }

    fn finish_if_done(&mut self, index: usize) {
        if !self.agents[index].is_busy() {
            self.start_next_turn(index);
            self.announce(index);
        }
    }

    /// Ends the current turn. A message sent during it still gets its reply.
    fn stop(&mut self, index: usize) {
        let agent = &mut self.agents[index];
        if !agent.is_busy() {
            return;
        }
        agent.beats.clear();
        agent.waiting = None;
        let open_call = agent
            .history
            .iter()
            .rfind(|item| item["type"] == "tool_call" && item["status"] == "running")
            .cloned();
        if let Some(mut call) = open_call {
            call["status"] = json!("canceled");
            self.emit(index, &call);
        }
        self.emit(index, &json!({ "type": "notification", "level": "info", "message": "Stopped." }));
        self.finish_if_done(index);
    }

    fn emit(&mut self, index: usize, item: &Value) {
        let agent = &mut self.agents[index];
        agent.record(item);
        let payload = json!({
            "agentId": agent.id,
            "epoch": EPOCH,
            "seq": agent.seq,
            "event": { "type": "timeline", "item": item },
        });
        self.reply("agent_stream", payload);
    }

    /// Sends the current state of an agent.
    fn announce(&mut self, index: usize) {
        self.changes += 1;
        let agent = &mut self.agents[index];
        agent.updated = self.changes;
        let payload = json!({ "kind": "upsert", "agent": agent.snapshot() });
        self.reply("agent_update", payload);
    }

    fn reply(&mut self, kind: &str, payload: Value) {
        let frame = json!({ "type": "session", "message": { "type": kind, "payload": payload } });
        self.outbox.push(TransportEvent::Message(frame.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{AgentStatus, CreateAgentParams, PermissionAnswer, build_hello};
    use crate::session::{Session, TimelineRow};

    /// A real client session joined to the demo, with a clock the test moves.
    struct Client {
        session: Session,
        demo: DemoServer,
        now: f64,
    }

    impl Client {
        fn connected() -> Self {
            let mut client = Self {
                session: Session::default(),
                demo: DemoServer::default(),
                now: 0.0,
            };
            client.session.begin_connecting();
            client.demo.connect();
            client.settle();
            client
        }

        fn send(&mut self, frames: Vec<String>) {
            for frame in frames {
                self.demo.receive(&frame);
            }
        }

        /// Delivers what is due at the current time and what the client answers to it.
        fn settle(&mut self) {
            loop {
                let events = self.demo.poll(self.now);
                if events.is_empty() {
                    return;
                }
                for event in events {
                    let frames = match event {
                        TransportEvent::Open => vec![build_hello("test", None)],
                        TransportEvent::Message(raw) => self.session.receive_text(&raw),
                        other => panic!("the demo never disconnects: {other:?}"),
                    };
                    self.send(frames);
                }
            }
        }

        /// Runs until no agent has anything left to do, only waking when the demo asks for it.
        fn run(&mut self) {
            for _ in 0..5_000 {
                self.settle();
                match self.demo.next_in(self.now) {
                    Some(secs) => self.now += secs,
                    None => return,
                }
            }
            panic!("the demo never comes to rest");
        }

        fn run_for(&mut self, secs: f64) {
            let end = self.now + secs;
            while self.now < end {
                self.now += 0.02;
                self.settle();
            }
        }

        fn open(&mut self, id: &str) {
            let frames = self.session.select_agent(id);
            self.send(frames);
            self.settle();
        }

        fn say(&mut self, text: &str) {
            self.session.composer_draft = text.into();
            let frames = self.session.send_composer_message();
            self.send(frames);
            self.settle();
        }

        fn answer(&mut self, answer: PermissionAnswer) {
            let id = self.session.selected_agent_permissions()[0].id.clone();
            let agent = self.session.selected_agent_id.clone().unwrap();
            let frames = self.session.respond_permission(&agent, &id, answer);
            self.send(frames);
            self.settle();
        }

        fn status(&self) -> AgentStatus {
            self.session.agent_status(self.session.selected_agent().unwrap())
        }

        fn last_reply(&self) -> &str {
            self.session
                .timeline_rows
                .iter()
                .rev()
                .find_map(|row| match row {
                    TimelineRow::Assistant { text, .. } => Some(text.as_str()),
                    _ => None,
                })
                .unwrap_or_default()
        }

        fn users(&self) -> usize {
            self.session
                .timeline_rows
                .iter()
                .filter(|row| matches!(row, TimelineRow::User { .. }))
                .count()
        }
    }

    const ALLOW: PermissionAnswer = PermissionAnswer::Allow { action_id: None };
    const DENY: PermissionAnswer = PermissionAnswer::Deny { action_id: None };

    #[test]
    fn opens_with_a_working_a_waiting_and_an_idle_agent() {
        let client = Client::connected();
        assert!(client.session.connection.is_connected());
        assert_eq!(client.session.workspaces.len(), 2);
        assert_eq!(client.session.providers.len(), 3);
        for agent in &client.session.agents {
            assert!(
                client.session.workspaces.iter().any(|w| Some(&w.id) == agent.workspace_id.as_ref()),
                "{} has no workspace",
                agent.id
            );
        }
        let status = |id: &str| {
            let agent = client.session.agents.iter().find(|a| a.id == id).unwrap();
            client.session.agent_status(agent)
        };
        assert_eq!(status(FIRST_AGENT), AgentStatus::Running);
        assert_eq!(status("demo-free-shipping"), AgentStatus::NeedsInput);
        assert_eq!(status("demo-checkout-copy"), AgentStatus::Idle);
    }

    #[test]
    fn the_answer_to_a_permission_decides_how_the_opening_ends() {
        for (answer, end, tests_ran) in [(ALLOW, "All three tests pass", true), (DENY, "I didn't run the tests", false)] {
            let mut client = Client::connected();
            client.open(FIRST_AGENT);
            client.run();
            assert_eq!(client.status(), AgentStatus::NeedsInput);
            client.answer(answer);
            assert_eq!(client.status(), AgentStatus::Running);
            client.run();
            assert_eq!(client.status(), AgentStatus::Idle);
            assert!(client.last_reply().starts_with(end), "{}", client.last_reply());
            let ran = client.session.timeline_rows.iter().any(|row| {
                matches!(row, TimelineRow::ToolCall { name, status, .. } if name == "Bash" && status == "completed")
            });
            assert_eq!(ran, tests_ran);
        }
    }

    #[test]
    fn replying_runs_a_script_and_sending_while_busy_queues_the_next_turn() {
        let mut client = Client::connected();
        client.open("demo-checkout-copy");
        assert_eq!(client.status(), AgentStatus::Idle);

        client.say("first");
        assert_eq!(client.status(), AgentStatus::Running);
        client.say("second");
        assert_eq!(client.users(), 3);

        client.run();
        assert_eq!(client.status(), AgentStatus::NeedsInput);
        client.answer(DENY);
        client.run();
        assert_eq!(client.status(), AgentStatus::Idle);
        assert!(client.last_reply().contains("This reply is scripted too"));
    }

    #[test]
    fn stopping_cancels_the_running_tool_and_does_not_drop_a_queued_message() {
        let mut client = Client::connected();
        client.open(FIRST_AGENT);
        client.run_for(2.0);
        client.say("try again");
        let frames = client.session.cancel_selected_agent();
        client.send(frames);
        client.settle();
        assert_eq!(client.status(), AgentStatus::Running);
        client.run();
        assert_eq!(client.status(), AgentStatus::NeedsInput);
    }

    #[test]
    fn a_new_agent_starts_on_its_prompt() {
        let mut client = Client::connected();
        let frames = client.session.create_agent(CreateAgentParams {
            provider: "claude".into(),
            cwd: "/home/demo/shop-checkout".into(),
            workspace_id: Some("checkout".into()),
            title: Some("Audit taxes".into()),
            initial_prompt: Some("Check VAT rounding".into()),
        });
        client.send(frames);
        client.settle();
        assert_eq!(client.session.selected_agent().unwrap().display_title(), "Audit taxes");
        assert_eq!(client.status(), AgentStatus::Running);
        client.run();
        assert_eq!(client.status(), AgentStatus::NeedsInput);
    }

    #[test]
    fn a_page_that_was_hidden_carries_on_at_normal_speed() {
        let mut client = Client::connected();
        client.open(FIRST_AGENT);
        client.run_for(0.6);
        let before = client.session.timeline_rows.len();
        client.now += 60.0;
        client.settle();
        assert!(client.session.timeline_rows.len() <= before + 1);
        assert_eq!(client.status(), AgentStatus::Running);
    }

    #[test]
    fn demo_workspaces_provide_files_and_diffs_for_explorer() {
        assert!(!demo_files_for_workspace(Some("checkout")).is_empty());
        assert!(!demo_diffs_for_workspace(Some("checkout")).is_empty());
        assert!(!demo_files_for_workspace(Some("shipping")).is_empty());
        assert!(!demo_diffs_for_workspace(Some("shipping")).is_empty());
    }
}
