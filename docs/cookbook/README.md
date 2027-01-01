# Contributor cookbook

Step-by-step contributor recipes with numbered verification steps. Contracts live in [subsystems/](../subsystems/README.md) and [guidelines/](../guidelines/README.md).

| Recipe | Use for |
| --- | --- |
| [updating-wire-protocol.md](updating-wire-protocol.md) | Changing TP1/TP3 frames/compression across Rust, C N-API, and `paseo/` |
| [profiling-tpui-frames.md](profiling-tpui-frames.md) | Optimizing TPUI hot paths with digest/pixel/ABABAB release verification |
| [updating-vendored-code.md](updating-vendored-code.md) | Syncing submodules, `fastframe-*`, `native/xterm`, `native/tpui/vendor`, and `porffor-revision` |

Other procedures:
- Non-Paseo TPUI backend: [backends.md](../reference/backends.md#add-a-backend)
- TPUI plugin adapter: [plugin-interface.md](../reference/plugin-interface.md#add-an-adapter)
- Model rate table refresh: [model-usage.md](../guides/model-usage.md#refresh-the-api-table)
- Releases: [releases.md](../releases/releases.md)
