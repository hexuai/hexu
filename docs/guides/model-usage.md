# Model and reasoning usage in hexu

Model picker displays prices without enabling Fast; reasoning menu shows effort hints beside levels and prices below (hover rates for unit, baseline, conditions).

[All docs](../README.md) · [Usage statistics](hexu-ui.md#statistics) · [Budgets](hexu-ui.md#budgets-and-voice) · [Refresh table](#refresh-the-api-table)

## Interpreting the numbers

- **Effort:** changes token/call volume, not per-token rate ("more tokens" = tendency). [Anthropic example](https://platform.claude.com/docs/en/build-with-claude/thinking/examples/comparing-effort-levels) (3 runs, 1 prompt): Opus 5.5 Max used ~5 to 10x Extra High output tokens (that model only).
- **Speed:** vs standard speed, same model (included usage/credits/API prices differ; differing input/output factors both shown).
- **Model multipliers:** agent credit scale (`≈` = estimate/rounded); per-request context thresholds apply.
- **No number:** no matching published rate; custom deployments, legacy plans, promotions, routing affect billing.

## Sources checked on 2026-12-29

- **Codex/OpenAI:** [overages](https://learn.chatgpt.com/docs/pricing#speed-multipliers), [API](https://developers.openai.com/api/docs/pricing), [reasoning](https://developers.openai.com/api/docs/guides/reasoning), [subagents](https://learn.chatgpt.com/docs/agent-configuration/subagents) (Ultra can delegate; Ultrafast = speed).
- **Claude/Anthropic:** [Effort](https://platform.claude.com/docs/en/build-with-claude/effort), [Ultrathink](https://code.claude.com/docs/en/model-config#use-ultrathink-for-one-off-deep-reasoning), [Ultracode](https://code.claude.com/docs/en/workflows), [Fast](https://code.claude.com/docs/en/fast-mode), [Haiku](https://platform.claude.com/docs/en/about-claude/pricing).
- **Grok Build/Cursor:** [usage](https://docs.grok.com/build/agents-window/models-and-pricing) (token/context/speed); [effort](https://docs.grok.com/cookbook/examples/reasoning-effort-evals) varies by task.
- **GitHub Copilot:** [usage rates](https://docs.github.com/en/copilot/reference/copilot-billing/models-and-pricing) (no legacy premium factors).
- **Factory/Kiro/Qoder:** [Factory](https://docs.factory.com/models), [Kiro](https://kiro.dev/docs/models/) (credits/thresholds), [Qoder](https://docs.qoder.com/qoder/model-selector).
- **Amp/Junie:** [Amp dial](https://ampcode.com/news/the-dial), [Junie Eco](https://junie.jetbrains.com/docs/junie-eco.html) alter routing.
- **Gemini/Antigravity:** [thinking](https://ai.google.dev/gemini-api/docs/thinking), [controls](https://antigravity.google/docs/models/) ("Flash" alone has no speed multiplier).
- **OpenCode/Pi/OMP/routed:** explicit provider+model ID (incl. nested); no cross-vendor fallback.

ACP catalog (Auggie, Autohand, Cline, CodeBuddy, CodeWhale, Cortex Code, Corust, Crow, Deep Agents, Devin, DimCode, Dirac, Fast Agent, FX, GJC, GLM, Goose, Hermes, Hoplite, Kilo, Kimi, MiniMax, Minion, Nova, Poolside, Qwen Code, Sigit, Stakpak, TRAE, VT Code) + plugin agents (Muse, Mistral Vibe): recognized efforts + exact catalog matches. [GLM](https://docs.z.ai/devpack/overview) bills token types separately; [Devin](https://docs.devin.ai/desktop/accounts/usage) uses multiple billing systems (no single effort multiplier).

## Refresh the API table

2026-12-29 verified [models.dev](https://models.dev/api.json) snapshot (10,883 models, 330 providers; SHA-256 `4797150656d9459436a2da0263f650471269e855cac4c4eac77ceb7f95dd3c8a`) → Rust table: 174 speed/tier prices (20 providers), 11 reasoning-token prices (no menu network/JSON; [license](https://github.com/hexuai/hexu-ui/blob/main/assets/prices/LICENSE)).

1. `bun scripts/hexu-ui-mode-rates.ts /path/to/api.json` (from the `hexu-ui` checkout)
2. Review [catalog.rs](https://github.com/hexuai/hexu-ui/blob/main/src/ui/mode_rates/catalog.rs).
3. Update date, hash, counts above.
4. Check rules/dated offers in [mode_rates.rs](https://github.com/hexuai/hexu-ui/blob/main/src/ui/mode_rates.rs).

[Statistics refresh](hexu-ui.md#statistics) = reporting only.
