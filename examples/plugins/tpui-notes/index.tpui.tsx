import { Button, Chip, Column, Row, Text, TextField, openPage, request, toast, useEffect, useState, type Tpui } from "tpui/plugin";

interface Notes { notes: string[] }
const list = () => request<Notes>("notes.list");
const add = (text: string) => request<Notes>("notes.add", { text });
const clear = () => request<Notes>("notes.clear");

function Page() {
  const [notes, setNotes] = useState<string[] | null>(null);
  const [draft, setDraft] = useState("");
  const show = (answer: Notes) => setNotes(answer.notes);
  useEffect(() => { list().then(show, (error) => toast(error.message)); }, []);
  return (
    <Column style={{ padding: 16, gap: 12 }}>
      <Row>
        <TextField value={draft} placeholder="New note" onChange={setDraft} />
        <Button label="Add" disabled={!draft} onPress={() => add(draft).then((answer) => { show(answer); setDraft(""); })} />
      </Row>
      {notes === null ? <Text muted>Loading</Text> : notes.map((note, i) => <Text key={i}>{note}</Text>)}
      <Button label="Clear" disabled={!notes?.length} onPress={() => clear().then(show)} />
    </Column>
  );
}

export default function contribute(tpui: Tpui) {
  tpui.page({ id: "notes", title: "TPUI Notes", icon: "NotebookPen", Component: Page });
  tpui.messageBoxItem({ id: "notes", Component: () => <Chip label="Notes" onPress={() => openPage("notes")} /> });
  tpui.action({ id: "notes.list", title: "List notes", effect: "read", run: list });
  tpui.action({
    id: "notes.add",
    title: "Add a note",
    input: { type: "object", properties: { text: { type: "string", minLength: 1 } }, required: ["text"] },
    run: ({ text }: { text: string }) => add(text),
  });
  tpui.action({ id: "notes.clear", title: "Delete all notes", slash: "clear-notes", run: clear });
}
