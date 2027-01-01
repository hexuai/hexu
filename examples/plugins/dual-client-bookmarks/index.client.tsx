import { useRpc, type PluginClientContext, type PluginSurfaceProps } from "@getpaseo/plugin/client";
import { SidebarRow, useToast } from "@getpaseo/plugin/client/ui";
import { useEffect, useState } from "react";
import { Linking, Pressable, ScrollView, Text, TextInput, View } from "react-native";
import { add, list, remove, type BookmarkList } from "./shared/contracts";

function Page({ theme }: PluginSurfaceProps) {
  const read = useRpc(list);
  const create = useRpc(add);
  const discard = useRpc(remove);
  const toast = useToast();
  const [data, setData] = useState<BookmarkList | null>(null);
  const [title, setTitle] = useState("");
  const [url, setUrl] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const run = (operation: () => Promise<BookmarkList>, clear = false) => {
    setBusy(true);
    setError("");
    return operation().then(
      (answer) => { setData(answer); if (clear) { setTitle(""); setUrl(""); } },
      (failure: Error) => setError(failure.message),
    ).finally(() => setBusy(false));
  };
  useEffect(() => { void run(() => read({})); }, []);

  const color = { color: theme.colors.foreground };
  const field = { ...color, padding: 8, backgroundColor: theme.colors.surface1 };
  return <ScrollView contentContainerStyle={{ padding: 16, gap: 12 }}>
    <Text style={{ ...color, fontWeight: "bold" }}>Shared bookmarks</Text>
    <TextInput style={field} value={title} onChangeText={setTitle} placeholder="Bookmark title"
      placeholderTextColor={theme.colors.foregroundMuted} accessibilityLabel="Bookmark title" />
    <TextInput style={field} value={url} onChangeText={setUrl} placeholder="https://example.com"
      placeholderTextColor={theme.colors.foregroundMuted} autoCapitalize="none" keyboardType="url" accessibilityLabel="URL" />
    <Pressable accessibilityRole="button" disabled={busy || !title.trim() || !url.trim()}
      onPress={() => run(() => create({ title, url }), true)}><Text style={color}>Add bookmark</Text></Pressable>
    <Pressable accessibilityRole="button" disabled={busy} onPress={() => run(() => read({}))}>
      <Text style={color}>Refresh</Text>
    </Pressable>
    {error ? <Text accessibilityRole="alert" style={{ color: theme.colors.statusDanger }}>{error}</Text> : null}
    {data && data.bookmarks.length === 0 ? <Text style={color}>No bookmarks yet.</Text> : null}
    {data?.bookmarks.map((bookmark) => <View key={bookmark.id} style={{ gap: 6, padding: 8, backgroundColor: theme.colors.surface1 }}>
      <Text style={color}>{bookmark.title}</Text>
      <Text style={{ color: theme.colors.foregroundMuted }}>{bookmark.url}</Text>
      <Pressable accessibilityRole="link" onPress={() => Linking.openURL(bookmark.url).catch(() => toast.show("Could not open the link"))}>
        <Text style={color}>Open link</Text>
      </Pressable>
      <Pressable accessibilityRole="button" disabled={busy} onPress={() => run(() => discard({ id: bookmark.id }))}>
        <Text style={color}>Remove bookmark</Text>
      </Pressable>
    </View>)}
  </ScrollView>;
}

export default function contribute(client: PluginClientContext) {
  const removeScreen = client.addScreen({ id: "bookmarks", title: "Shared Bookmarks", Component: Page });
  const removeSidebar = client.addSidebarHeaderItem({
    id: "bookmarks",
    title: "Shared Bookmarks",
    Component: ({ currentScreen, openScreen }) => (
      <SidebarRow icon="Bookmark" label="Shared Bookmarks" active={currentScreen?.screenId === "bookmarks"}
        onPress={() => openScreen({ screenId: "bookmarks" })} />
    ),
  });
  return () => { removeSidebar(); removeScreen(); };
}
