import type { PluginClientContext } from "@getpaseo/plugin/client";

// TPUI renders the pinned Manager chat natively at the very top of the left sidebar.
// Keep a lightweight client entry so plugin hosts that inspect client modules load cleanly.
export default function contribute(_client: PluginClientContext) {
  return () => {};
}
