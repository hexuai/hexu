# Example plugins for hexu-ui

Same plugin three ways (notes page, composer item, Manager actions):
- [hexu-ui-notes](hexu-ui-notes): hexu-ui-only (`index.hexu.tsx`).
- [paseo-notes](paseo-notes): Paseo (`index.client.tsx`); also Paseo web/mobile.
- [dsh-notes](dsh-notes): DeepSeek Harness (`lib/client.js`); UI also runs in DeepSeek Harness with a host half (lacked by this example).

All share `index.server.ts` (daemon-side). Install: `paseo plugin install /path/to/folder`, compile in hexu-ui **Settings → Plugins**. With both `index.hexu.tsx` and `index.client.tsx`, hexu-ui uses first, Paseo apps second. Verify: `make porffor-plugin-error-check` (compiles the examples and exercises them against their server code). Adapters: [Plugin interface](../../docs/reference/plugin-interface.md).
