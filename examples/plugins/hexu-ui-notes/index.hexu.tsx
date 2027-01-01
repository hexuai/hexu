import { Button, Chip, Column, Row, Text, TextField, openPage, request, toast, useEffect, useState, type HexuUi } from "hexu/plugin";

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

export default function contribute(hexu_ui: HexuUi) {
  hexu_ui.page({ id: "notes", title: "hexu Notes", icon: "NotebookPen", Component: Page });
  hexu_ui.messageBoxItem({ id: "notes", Component: () => <Chip label="Notes" onPress={() => openPage("notes")} /> });
  hexu_ui.action({ id: "notes.list", title: "List notes", effect: "read", run: list });
  hexu_ui.action({
    id: "notes.add",
    title: "Add a note",
    input: { type: "object", properties: { text: { type: "string", minLength: 1 } }, required: ["text"] },
    run: ({ text }: { text: string }) => add(text),
  });
  hexu_ui.action({ id: "notes.clear", title: "Delete all notes", slash: "clear-notes", run: clear });
}
