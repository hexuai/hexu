# Plugin research

Use the [plugin interface](../../reference/plugin-interface.md) for shipped entry points, metadata and action policy. The [daemon proposal](../daemon-adapters.md#where-plugins-run) separates provider bindings, core operations and window components. The [DeepSeek Harness review](deepseek-harness.md) maps upstream concepts to the current contracts and proposed isolation boundaries.

| Proposal | Owner | What must hold before enabling it |
| --- | --- | --- |
| [Secrets Vault](secrets-vault.md) | Native broker | A plugin can request a permitted operation without receiving the key. |
| [WebAssembly host](wasm-host.md) | Client runtime | A guest can call only the host functions granted for that instance. |

Keep proposals outside the release input. Move an implemented contract into the relevant reference and link its tests. A compatibility test against a sample plugin establishes that path only.
