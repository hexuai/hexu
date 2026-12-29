# Model and reasoning usage in TPUI

The model picker shows the price of an option when available. Choosing a model alone does
not turn on Fast. The reasoning menu shows effort hints beside the levels and separate
pricing below them. Hover a rate for its unit, baseline and conditions.

## Interpreting the numbers

- **Effort** changes how many tokens or agent calls a task can use. “More tokens” describes
  a tendency. In [Anthropic’s three-run example](https://platform.claude.com/docs/en/build-with-claude/thinking/examples/comparing-effort-levels),
  Opus 5.5 Max used about 5–10× the output tokens of Extra High on one prompt.
  Only that model gets this sample. The price per token did not change.
- **Speed** compares the same model at standard speed. Included usage, paid credits and API
  token prices can differ. Where the input and output factors differ, both are shown.
- **Model multipliers** use the agent’s credit scale. Values marked ≈ are estimates or
  rounded ratios. Context thresholds apply to individual requests.
- **No number** means TPUI lacks a matching published rate. Custom deployments, legacy
  plans, promotions and routing can affect the actual bill.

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

The review also covered the remaining ACP catalog entries (Auggie, Autohand, Cline, CodeBuddy,
CodeWhale, Cortex Code, Corust, Crow, Deep Agents, Devin, DimCode, Dirac, Fast Agent, FX, GJC,
GLM, Goose, Hermes, Hoplite, Kilo, Kimi, MiniMax, Minion, Nova, Poolside, Qwen Code, Sigit,
Stakpak, TRAE and VT Code) and plugin agents such as Muse and Mistral Vibe. TPUI uses
recognized effort levels and exact catalog matches where possible. For example,
[GLM’s coding plan](https://docs.z.ai/devpack/overview) bills each token type separately
and [Devin](https://docs.devin.ai/desktop/accounts/usage) has multiple billing systems.
Neither gives one effort multiplier to apply across accounts.

## Refresh the API table

The [models.dev catalog](https://models.dev/api.json) snapshot contained 10,883 model
entries across 330 providers. It yielded 174 comparable speed and service-tier prices
from 20 providers, plus 11 distinct reasoning-token prices. The generated Rust table
keeps network and JSON work out of menu rendering. The [license](../../native/tpui/assets/prices/LICENSE)
is bundled with the price data.

To reproduce the table, use the 2026-12-29 snapshot with SHA-256
`4797150656d9459436a2da0263f650471269e855cac4c4eac77ceb7f95dd3c8a`.
Run `bun scripts/tpui-mode-rates.ts /path/to/api.json` from the repository root.
For a refresh, verify the new snapshot, review the generated diff and update the date,
hash and counts here. Check agent-specific rules and dated offers in
`native/tpui/src/ui/mode_rates.rs` separately. The Statistics price refresh only
affects reporting.
