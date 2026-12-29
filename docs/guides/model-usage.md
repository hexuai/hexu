# Model and reasoning usage in TPUI

The model picker shows prices where available; choosing a model does not turn on Fast. The reasoning menu shows effort hints beside the levels and separate prices below. Hover a rate for its unit, baseline and conditions.

## Interpreting the numbers

- **Effort** changes how many tokens or agent calls a task can use, not the price per token. “More tokens” is
  a tendency. In [Anthropic’s three-run example](https://platform.claude.com/docs/en/build-with-claude/thinking/examples/comparing-effort-levels),
  Opus 5.5 Max used about 5–10× the output tokens of Extra High on one prompt; only that model gets this sample.
- **Speed** compares with the same model at standard speed. Included usage, paid credits and API
  prices can differ. Differing input and output factors are both shown.
- **Model multipliers** use the agent’s credit scale. ≈ marks estimates or
  rounded ratios. Context thresholds apply per request.
- **No number**: no matching published rate. Custom deployments, legacy
  plans, promotions and routing can change the bill.

## Sources checked on 2026-12-29

| Route | What determines the hint |
| --- | --- |
| Codex and OpenAI | [Included usage and paid overages](https://learn.chatgpt.com/docs/pricing#speed-multipliers), [API price tiers](https://developers.openai.com/api/docs/pricing), [reasoning](https://developers.openai.com/api/docs/guides/reasoning) and [subagents](https://learn.chatgpt.com/docs/agent-configuration/subagents). Ultra can delegate work. Ultrafast is a speed tier. |
| Claude Code and Anthropic | [Effort](https://platform.claude.com/docs/en/build-with-claude/effort), [Ultrathink](https://code.claude.com/docs/en/model-config#use-ultrathink-for-one-off-deep-reasoning), [Ultracode workflows](https://code.claude.com/docs/en/workflows), [Fast and usage credits](https://code.claude.com/docs/en/fast-mode) and [Haiku context pricing](https://platform.claude.com/docs/en/about-claude/pricing). |
| Grok Build and Cursor | [Additional usage](https://docs.grok.com/build/agents-window/models-and-pricing) by token type, context and speed. [Reasoning effort](https://docs.grok.com/cookbook/examples/reasoning-effort-evals) varies by task. |
| GitHub Copilot | [Usage-based model rates](https://docs.github.com/en/copilot/reference/copilot-billing/models-and-pricing). Legacy premium request factors are excluded. |
| Factory Droid, Kiro and Qoder | [Factory model IDs](https://docs.factory.com/models), [Kiro’s credit scale and thresholds](https://kiro.dev/docs/models/) and [Qoder’s estimated multipliers](https://docs.qoder.com/qoder/model-selector). |
| Amp and Junie | [Amp’s mode dial](https://ampcode.com/news/the-dial) and [Junie Eco](https://junie.jetbrains.com/docs/junie-eco.html) change model routing. |
| Gemini and Antigravity | [Thinking budgets](https://ai.google.dev/gemini-api/docs/thinking) and [model controls](https://antigravity.google/docs/models/) describe reasoning depth. A model named Flash alone carries no speed multiplier. |
| OpenCode, Pi, OMP and routed agents | Use the explicit provider and model ID, including nested routes. A provider’s price never falls back to a different vendor selling a model with the same name. |

The review also covered the other ACP catalog entries (Auggie, Autohand, Cline, CodeBuddy,
CodeWhale, Cortex Code, Corust, Crow, Deep Agents, Devin, DimCode, Dirac, Fast Agent, FX, GJC,
GLM, Goose, Hermes, Hoplite, Kilo, Kimi, MiniMax, Minion, Nova, Poolside, Qwen Code, Sigit,
Stakpak, TRAE, VT Code) and plugin agents such as Muse and Mistral Vibe. TPUI uses
recognized effort levels and exact catalog matches where possible.
[GLM’s coding plan](https://docs.z.ai/devpack/overview) bills each token type separately
and [Devin](https://docs.devin.ai/desktop/accounts/usage) has several billing systems, so
neither has one effort multiplier for all accounts.

## Refresh the API table

The [models.dev catalog](https://models.dev/api.json) snapshot of 2026-12-29 (10,883 model
entries, 330 providers) yielded 174 comparable speed and service-tier prices
from 20 providers and 11 distinct reasoning-token prices. The generated Rust table
keeps network and JSON work out of menu rendering. The [license](../../native/tpui/assets/prices/LICENSE)
ships with the data.

To reproduce it, run `bun scripts/tpui-mode-rates.ts /path/to/api.json` from the repository root on the snapshot with SHA-256
`4797150656d9459436a2da0263f650471269e855cac4c4eac77ceb7f95dd3c8a`.
To refresh, verify the new snapshot, review the generated diff and update the date,
hash and counts here. Check agent-specific rules and dated offers in
`native/tpui/src/ui/mode_rates.rs` separately. The Statistics price refresh affects only
reporting.
