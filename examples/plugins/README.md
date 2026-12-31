# Example plugins for TPUI

The same small plugin three times: a page with notes, an item in the message box and actions for the Manager. Copy the one that fits.

| Folder | Written for | Its UI also shows in |
| --- | --- | --- |
| [tpui-notes](tpui-notes) | TPUI itself (`index.tpui.tsx`) | Nothing else |
| [paseo-notes](paseo-notes) | Paseo (`index.client.tsx`) | The Paseo web and mobile apps |
| [dsh-notes](dsh-notes) | DeepSeek Harness (`lib/client.js`) | DeepSeek Harness, with a host half that this example lacks |

All three keep their server code in `index.server.ts`, which the Paseo daemon runs. Install one with `paseo plugin install /path/to/folder`, then compile it under **Settings → Plugins** in TPUI.

A folder can have `index.tpui.tsx` and `index.client.tsx`. TPUI then uses the first and the Paseo apps the second.

`make porffor-plugin-error-check` compiles the examples and uses them against their server code. [Plugin interface](../../docs/reference/plugin-interface.md) describes the adapters.
