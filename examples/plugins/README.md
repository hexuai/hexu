# Example plugins for TPUI

Same plugin three ways (notes page, composer item, Manager actions):
- [tpui-notes](tpui-notes): TPUI-only (`index.tpui.tsx`).
- [paseo-notes](paseo-notes): Paseo (`index.client.tsx`); also Paseo web/mobile.
- [dsh-notes](dsh-notes): DeepSeek Harness (`lib/client.js`); UI also runs in DeepSeek Harness with a host half (lacked by this example).

All share `index.server.ts` (daemon-side). Install: `paseo plugin install /path/to/folder`, compile in TPUI **Settings → Plugins**. With both `index.tpui.tsx` and `index.client.tsx`, TPUI uses first, Paseo apps second. Verify: `make porffor-plugin-error-check` (compiles the examples and exercises them against their server code). Adapters: [Plugin interface](../../docs/reference/plugin-interface.md).
