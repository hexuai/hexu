import type {
  PluginClientContext,
  PluginComposerPillItemProps,
  PluginWorkspacePanelProps,
  PluginSidebarItemProps,
} from "@getpaseo/plugin/client";
import { ComposerPill, SidebarRow } from "@getpaseo/plugin/client/ui";
import { SortieScreen } from "./client/screen";

function SortieItem({ currentScreen, openScreen }: PluginSidebarItemProps) {
  return (
    <SidebarRow
      icon="Server"
      active={currentScreen?.screenId === "sessions"}
      onPress={() => openScreen({ screenId: "sessions" })}
    />
  );
}

function SortieWorkspacePanel(props: PluginWorkspacePanelProps) {
  return <SortieScreen {...props} params={{ workspaceId: props.workspaceId }} />;
}

export default function contribute(client: PluginClientContext) {
  const sessionsScreen = {
    id: "sessions",
    title: "Sortie",
    Component: SortieScreen,
    workspaceScope: "sortie",
  };
  const screen = client.addScreen(sessionsScreen);
  const item = client.addSidebarHeaderItem({
    id: "sortie",
    title: "Sortie",
    Component: SortieItem,
  });
  // hexu-ui places the compiled screen itself in its Explorer.
  const cleanups = [screen, item];
  if (typeof client.workspaceLayout === "function" && typeof client.addComposerPillItem === "function") {
    cleanups.push(client.addWorkspacePanel({
      id: "workspace-sessions",
      title: "Sortie",
      icon: "Server",
      locations: ["explorer"],
      Component: SortieWorkspacePanel,
    }));
    const WorkspacePill = ({ workspaceId }: PluginComposerPillItemProps) => (
      <ComposerPill icon="Server" label="Sortie" onPress={() => {
        const workspace = client.workspaceLayout(workspaceId);
        workspace.open({ panelId: "workspace-sessions" }, { placement: { type: "explorer" } });
        workspace.explorer.show();
      }} />
    );
    cleanups.push(client.addComposerPillItem({
      id: "workspace-sessions",
      title: "Open Sortie sessions for this workspace",
      Component: WorkspacePill,
    }));
  }
  return () => {
    for (const cleanup of cleanups.reverse()) cleanup();
  };
}
