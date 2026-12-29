import type {
  PluginClientContext,
  PluginSidebarItemProps,
} from "@getpaseo/plugin/client";
import { SidebarRow } from "@getpaseo/plugin/client/ui";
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

export default function contribute(client: PluginClientContext) {
  const screen = client.addScreen({
    id: "sessions",
    title: "Sortie",
    Component: SortieScreen,
  });
  const item = client.addSidebarHeaderItem({
    id: "sortie",
    title: "Sortie",
    Component: SortieItem,
  });
  return () => {
    item();
    screen();
  };
}
