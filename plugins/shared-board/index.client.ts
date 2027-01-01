import type { PluginClientContext } from "@getpaseo/plugin/client";
import { BoardPanel } from "./client/panel";

export default function contribute(client: PluginClientContext) {
  return client.addWorkspacePanel({
    id: "shared-board",
    title: "Shared Board",
    icon: "MessagesSquare",
    locations: ["explorer"],
    Component: BoardPanel,
  });
}
