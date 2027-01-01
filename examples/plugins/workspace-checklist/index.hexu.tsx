import {
  Button, Column, Divider, Row, Switch, Text, TextField, openPage, request, useEffect, useState,
  type HexuUi, type PlaceProps,
} from "hexu/plugin";

interface Item { id: string; text: string; done: boolean }
interface Checklist { items: Item[] }

function ChecklistPanel({ workspaceId }: { workspaceId: string }) {
  const [items, setItems] = useState<Item[] | null>(null);
  const [draft, setDraft] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [deleting, setDeleting] = useState("");
  const run = (method: string, input = {}) => {
    setBusy(true);
    setError("");
    return request<Checklist>(method, { workspaceId, ...input }).then(
      (answer) => {
        setItems(answer.items);
        if (method === "checklist.add") setDraft("");
        if (method === "checklist.delete") setDeleting("");
      },
      (failure: Error) => setError(failure.message),
    ).finally(() => setBusy(false));
  };
  useEffect(() => { void run("checklist.list"); }, []);

  return (
    <Column style={{ padding: 16, gap: 12 }}>
      <Text bold>Workspace checklist</Text>
      <Text muted>{items ? items.filter((item) => item.done).length + " of " + items.length + " done" : "Loading checklist"}</Text>
      <Row>
        <TextField value={draft} placeholder="New checklist item" onChange={setDraft} />
        <Button label="Add" disabled={busy || !draft.trim()} onPress={() => run("checklist.add", { text: draft })} />
        <Button label="Refresh" disabled={busy} onPress={() => run("checklist.list")} />
      </Row>
      {error ? <Text>{error}</Text> : null}
      <Divider />
      {items && items.length === 0 ? <Text muted>No items yet. Add the first step above.</Text> : null}
      {items?.map((item) => (
        <Row key={item.id}>
          <Switch label={item.text} value={item.done} disabled={busy} onChange={() => run("checklist.toggle", { id: item.id })} />
          {deleting === item.id ? <Row>
            <Button label="Confirm delete" disabled={busy} onPress={() => run("checklist.delete", { id: item.id })} />
            <Button label="Cancel" onPress={() => setDeleting("")} />
          </Row> : <Button label="Delete" disabled={busy} onPress={() => setDeleting(item.id)} />}
        </Row>
      ))}
    </Column>
  );
}

function Page({ workspaceId }: PlaceProps) {
  return workspaceId
    ? <ChecklistPanel key={workspaceId} workspaceId={workspaceId} />
    : <Column style={{ padding: 16 }}><Text>Select a workspace to see its checklist.</Text></Column>;
}

const workspace = { type: "string", minLength: 1, maxLength: 128 };
export default function contribute(ui: HexuUi) {
  ui.page({ id: "checklist", title: "Workspace Checklist", icon: "ListChecks", Component: Page });
  ui.action({ id: "checklist.open", title: "Open workspace checklist", slash: "checklist", run: () => openPage("checklist") });
  ui.action({
    id: "checklist.list", title: "List checklist items", effect: "read",
    input: { type: "object", properties: { workspaceId: workspace }, required: ["workspaceId"] },
    run: (input) => request("checklist.list", input),
  });
  ui.action({
    id: "checklist.add", title: "Add checklist item", effect: "change",
    input: {
      type: "object", properties: { workspaceId: workspace, text: { type: "string", minLength: 1, maxLength: 160 } },
      required: ["workspaceId", "text"],
    },
    run: (input) => request("checklist.add", input),
  });
  ui.action({
    id: "checklist.toggle", title: "Toggle checklist item", effect: "change",
    input: {
      type: "object", properties: { workspaceId: workspace, id: { type: "string", format: "uuid" } },
      required: ["workspaceId", "id"],
    },
    run: (input) => request("checklist.toggle", input),
  });
}
