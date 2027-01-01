# DeepSeek Harness architecture review

Against [upstream c66d0951](https://github.com/deepseek-ai/deepseek-harness/tree/c66d0951286d8351e85186dc50d660ae2703ba4c), the strongest fit is to bind each operation to a specific implementation and execution environment. Keep the [Paseo mobile contract](../../reference/plugin-interface.md#paseo-mobile-compatibility) independent. Loading a DSH client module in TPUI supplies neither a DSH daemon nor an agent runtime.

## Apply to Manager actions

Upstream [ToolStep](https://github.com/deepseek-ai/deepseek-harness/blob/c66d0951286d8351e85186dc50d660ae2703ba4c/packages/core/tools/src/step.ts) compares the selected tool definition with the one captured for a model step. Its [registry](https://github.com/deepseek-ai/deepseek-harness/blob/c66d0951286d8351e85186dc50d660ae2703ba4c/packages/core/tools/src/registry.ts) gives each contribution a distinct cleanup function.

Manager already checks the current effect before dispatch. Looking up the handler again by name alone could run a replacement. Bind a single-use check to the live registration for the interval from description to execution. The [message contract](../../reference/plugin-interface.md#messages) and [compiled regression test](../../../scripts/porffor-plugin-error-check.ts) cover this interval. A check is local correlation data. It cannot authenticate a plugin, grant user consent or prevent an author from mislabeling a write.

## Carry into the shared core

| Upstream concept | Hexu decision | Test before enabling |
| --- | --- | --- |
| [Execution hosts](https://github.com/deepseek-ai/deepseek-harness/blob/c66d0951286d8351e85186dc50d660ae2703ba4c/docs/subsystems/exec-host.md) | Bind file operations, Git, subprocesses, PTYs and language servers to one execution target. Keep the UI host, daemon host and execution target distinct. | Give a guest and host the same path with different contents. All five services must observe the guest copy or refuse. |
| [Permission presets](https://github.com/deepseek-ai/deepseek-harness/blob/c66d0951286d8351e85186dc50d660ae2703ba4c/docs/subsystems/permission-presets.md) | Keep approval policy separate from filesystem and network enforcement. Record requested and effective policy on the selected target. | A confirmed operation still fails when a required mount restriction, cgroup limit or guest policy cannot be enforced. |
| [Live events and session records](https://github.com/deepseek-ai/deepseek-harness/blob/c66d0951286d8351e85186dc50d660ae2703ba4c/docs/architecture.md#session-log) | Distinguish transient output, settled attempts and imported observations. Keep Parquet an opt-in consumer. Track each projection’s accepted source position independently. | Disconnect mid-stream, then replay a final message twice. Count one settlement and preserve any explicit gap. |
| [Scoped registrations](https://github.com/deepseek-ai/deepseek-harness/blob/c66d0951286d8351e85186dc50d660ae2703ba4c/docs/cordis-primer.md) | Give subscriptions, actions and service handles one owner. Roll back partial startup. Remove only that owner’s contributions on unload. | A failed load leaves no commands. Late cleanup from an old instance cannot remove its replacement. |
| [Client modules](https://github.com/deepseek-ai/deepseek-harness/blob/c66d0951286d8351e85186dc50d660ae2703ba4c/docs/subsystems/client-modules.md) | Resolve one set of enabled packages, then select entry points for the actual host. Preserve manifest IDs, platform requirements and user choices. | A dual package resolves to a Hermes bundle on mobile and native code on desktop. A server-only package creates no phantom panel. |
| [Application profiles](https://github.com/deepseek-ai/deepseek-harness/blob/c66d0951286d8351e85186dc50d660ae2703ba4c/docs/architecture.md#profiles-and-bundles) | Give CLI, desktop and embedded consumers the same operation descriptors. Each host publishes the subset it implements. | Compare input shapes, effects, refusal codes and pagination across consumers for every shared operation. |

Start with execution identity before adding remote writes. Keep policy, user confirmation, credential access and launch authority in trusted host code. A complete Cordis runtime, arbitrary remote function execution and a second session database would add new trust or migration obligations without solving the current adapter gaps.
