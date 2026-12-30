import type {
  PluginClientContext,
  PluginComposerPillItemProps,
  PluginSidebarItemProps,
  PluginWorkspacePanelProps,
} from "@getpaseo/plugin/client";
import { ComposerPill, SidebarRow } from "@getpaseo/plugin/client/ui";
import { CuaScreen } from "./client/screen";

function CuaSidebarItem({ currentScreen, openScreen }: PluginSidebarItemProps) {
  return (
    <SidebarRow
      icon="Monitor"
      active={currentScreen?.screenId === "cua"}
      onPress={() => openScreen({ screenId: "cua" })}
    />
  );
}

function CuaWorkspacePanel(props: PluginWorkspacePanelProps) {
  return <CuaScreen {...props} params={{ workspaceId: props.workspaceId }} />;
}

export default function contribute(client: PluginClientContext) {
  const screen = client.addScreen({
    id: "cua",
    title: "Computer Use",
    Component: CuaScreen,
  });
  const item = client.addSidebarHeaderItem({
    id: "cua",
    title: "Computer Use",
    Component: CuaSidebarItem,
  });
  const cleanups = [screen, item];

  if (
    typeof client.workspaceLayout === "function" &&
    typeof client.addComposerPillItem === "function"
  ) {
    cleanups.push(
      client.addWorkspacePanel({
        id: "workspace-cua",
        title: "Computer Use",
        icon: "Monitor",
        locations: ["explorer"],
        Component: CuaWorkspacePanel,
      }),
    );
    const WorkspacePill = ({ workspaceId }: PluginComposerPillItemProps) => (
      <ComposerPill
        icon="Monitor"
        label="Computer Use"
        onPress={() => {
          const workspace = client.workspaceLayout(workspaceId);
          workspace.open(
            { panelId: "workspace-cua" },
            { placement: { type: "explorer" } },
          );
          workspace.explorer.show();
        }}
      />
    );
    cleanups.push(
      client.addComposerPillItem({
        id: "workspace-cua",
        title: "Open Computer Use",
        Component: WorkspacePill,
      }),
    );
  }

  return () => {
    for (const cleanup of cleanups.reverse()) cleanup();
  };
}
