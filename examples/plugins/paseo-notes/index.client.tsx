import { useRpc, useToast, type PluginClientContext } from "@getpaseo/plugin/client";
import { useEffect, useState } from "react";
import { Pressable, Text, TextInput, View } from "react-native";
import { addNote, clearNotes, listNotes } from "./shared/contracts";

function Page({ theme }: { theme: { colors: Record<string, string> } }) {
  const [notes, setNotes] = useState<string[] | null>(null);
  const [draft, setDraft] = useState("");
  const list = useRpc(listNotes);
  const add = useRpc(addNote);
  const clear = useRpc(clearNotes);
  const toast = useToast();
  const show = (answer: { notes: string[] }) => setNotes(answer.notes);
  const failed = (error: unknown) => toast.show(error instanceof Error ? error.message : String(error));
  useEffect(() => { list({}).then(show, failed); }, []);
  const color = { color: theme.colors.foreground };
  return (
    <View style={{ padding: 16, gap: 12 }}>
      <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
        <TextInput value={draft} placeholder="New note" onChangeText={setDraft} style={color} />
        <Pressable disabled={!draft} onPress={() => { add({ text: draft }).then((answer) => { show(answer); setDraft(""); }, failed); }}>
          <Text style={color}>Add</Text>
        </Pressable>
      </View>
      {notes === null ? <Text style={color}>Loading</Text> : notes.map((note, i) => <Text key={i} style={color}>{note}</Text>)}
      <Pressable disabled={!notes?.length} onPress={() => { clear({}).then(show, failed); }}>
        <Text style={color}>Clear</Text>
      </Pressable>
    </View>
  );
}

export default function contribute(client: PluginClientContext) {
  client.addScreen({ id: "notes", title: "Paseo Notes", icon: "NotebookPen", Component: Page });
  client.addComposerPill({
    id: "notes",
    Component: () => (
      <Pressable onPress={() => client.openScreen({ screenId: "notes" })}>
        <Text>Notes</Text>
      </Pressable>
    ),
  });
}
