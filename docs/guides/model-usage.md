# Model and reasoning usage in TPUI

The model picker shows available prices without enabling Fast. The reasoning menu shows effort hints beside levels and separate prices below; hover any rate for unit, baseline, and conditions.

[All documentation](../README.md) · [Usage statistics](tpui.md#statistics) · [Budget settings](tpui.md#budgets-and-voice) · [Refresh the API table](#refresh-the-api-table)

## Interpreting the numbers

Read each hint in the context of the selected model, speed and billing route.

- **Effort:** changes token/call volume, not per-token price ("more tokens" is a tendency). In [Anthropic's three-run example](https://platform.claude.com/docs/en/build-with-claude/thinking/examples/comparing-effort-levels), Opus 5.5 Max used ~5-10× Extra High output tokens on one prompt (shown for that model only).
- **Speed:** vs same model at standard speed (included usage, paid credits, API prices can differ; differing input/output factors both shown).
- **Model multipliers:** agent credit scale (`≈` = estimate/rounded); context thresholds apply per request.
- **No number:** no matching published rate; custom deployments, legacy plans, promotions, and routing can alter billing.

## Sources checked on 2026-12-29

Use the source for the provider and billing route selected in the picker.

- **Codex / OpenAI:** [usage & overages](https://learn.chatgpt.com/docs/pricing#speed-multipliers), [API tiers](https://developers.openai.com/api/docs/pricing), [reasoning](https://developers.openai.com/api/docs/guides/reasoning), [subagents](https://learn.chatgpt.com/docs/agent-configuration/subagents) (Ultra can delegate; Ultrafast is a speed tier).
- **Claude / Anthropic:** [Effort](https://platform.claude.com/docs/en/build-with-claude/effort), [Ultrathink](https://code.claude.com/docs/en/model-config#use-ultrathink-for-one-off-deep-reasoning), [Ultracode](https://code.claude.com/docs/en/workflows), [Fast](https://code.claude.com/docs/en/fast-mode), [Haiku context](https://platform.claude.com/docs/en/about-claude/pricing).
- **Grok Build / Cursor:** [additional usage](https://docs.grok.com/build/agents-window/models-and-pricing) (token/context/speed); [effort](https://docs.grok.com/cookbook/examples/reasoning-effort-evals) varies by task.
- **GitHub Copilot:** [usage-based rates](https://docs.github.com/en/copilot/reference/copilot-billing/models-and-pricing) (excludes legacy premium factors).
- **Factory / Kiro / Qoder:** [Factory IDs](https://docs.factory.com/models), [Kiro credits/thresholds](https://kiro.dev/docs/models/), [Qoder multipliers](https://docs.qoder.com/qoder/model-selector).
- **Amp / Junie:** [Amp dial](https://ampcode.com/news/the-dial) & [Junie Eco](https://junie.jetbrains.com/docs/junie-eco.html) alter routing.
- **Gemini / Antigravity:** [thinking budgets](https://ai.google.dev/gemini-api/docs/thinking), [model controls](https://antigravity.google/docs/models/) ("Flash" alone has no speed multiplier).
- **OpenCode / Pi / OMP / routed:** explicit provider+model ID (incl. nested routes); never falls back across vendors.

Also reviewed ACP catalog (Auggie, Autohand, Cline, CodeBuddy, CodeWhale, Cortex Code, Corust, Crow, Deep Agents, Devin, DimCode, Dirac, Fast Agent, FX, GJC, GLM, Goose, Hermes, Hoplite, Kilo, Kimi, MiniMax, Minion, Nova, Poolside, Qwen Code, Sigit, Stakpak, TRAE, VT Code) and plugin agents (Muse, Mistral Vibe) using recognized efforts and exact catalog matches where possible. [GLM](https://docs.z.ai/devpack/overview) bills token types separately and [Devin](https://docs.devin.ai/desktop/accounts/usage) has multiple billing systems (no single effort multiplier).

## Refresh the API table

2026-12-29 [models.dev](https://models.dev/api.json) snapshot (10,883 models, 330 providers) → 174 comparable speed/tier prices (20 providers) and 11 reasoning-token prices in a generated Rust table (avoids menu network/JSON; [license](../../native/tpui/assets/prices/LICENSE)).

To reproduce the table, use the snapshot with SHA-256 `4797150656d9459436a2da0263f650471269e855cac4c4eac77ceb7f95dd3c8a`. To refresh it, use a new verified snapshot.

1. Run `bun scripts/tpui-mode-rates.ts /path/to/api.json` from the repository root.
2. Review the [generated table](../../native/tpui/src/ui/mode_rates/catalog.rs) diff.
3. Update the date, hash and counts above for a new snapshot.
4. Check agent rules and dated offers in [mode_rates.rs](../../native/tpui/src/ui/mode_rates.rs).

The [Statistics price refresh](tpui.md#statistics) affects reporting only.
