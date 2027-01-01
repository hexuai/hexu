import { Button, Column, Row, Text, TextField, openUrl, request, useEffect, useState, type HexuUi } from "hexu/plugin";
import { add, list, remove, type BookmarkList } from "./shared/contracts";

function Page() {
  const [data, setData] = useState<BookmarkList | null>(null);
  const [title, setTitle] = useState("");
  const [url, setUrl] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  const run = (method: string, input = {}) => {
    setBusy(true);
    setError("");
    return request<BookmarkList>(method, input).then(
      (answer) => { setData(answer); if (method === add.name) { setTitle(""); setUrl(""); } },
      (failure: Error) => setError(failure.message),
    ).finally(() => setBusy(false));
  };
  useEffect(() => { void run(list.name); }, []);

  return <Column style={{ padding: 16, gap: 12 }}>
    <Text bold>Shared bookmarks</Text>
    <TextField value={title} placeholder="Bookmark title" onChange={setTitle} />
    <TextField value={url} placeholder="https://example.com" onChange={setUrl} />
    <Row>
      <Button label="Add bookmark" disabled={busy || !title.trim() || !url.trim()}
        onPress={() => run(add.name, { title, url })} />
      <Button label="Refresh" disabled={busy} onPress={() => run(list.name)} />
    </Row>
    {error ? <Text>{error}</Text> : null}
    {data && data.bookmarks.length === 0 ? <Text muted>No bookmarks yet.</Text> : null}
    {data?.bookmarks.map((bookmark) => <Column key={bookmark.id}>
      <Text bold>{bookmark.title}</Text>
      <Text muted>{bookmark.url}</Text>
      <Row>
        <Button label="Open link" onPress={() => openUrl(bookmark.url)} />
        <Button label="Remove bookmark" disabled={busy} onPress={() => run(remove.name, { id: bookmark.id })} />
      </Row>
    </Column>)}
  </Column>;
}

export default function contribute(ui: HexuUi) {
  ui.page({ id: "bookmarks", title: "Shared Bookmarks", icon: "Bookmark", Component: Page });
  ui.action({ id: list.name, title: "List bookmarks", effect: "read", run: () => request(list.name) });
  ui.action({
    id: add.name, title: "Add bookmark", effect: "change",
    input: {
      type: "object", properties: { title: { type: "string", minLength: 1, maxLength: 80 }, url: { type: "string", maxLength: 512 } },
      required: ["title", "url"],
    },
    run: (input) => request(add.name, input),
  });
  ui.action({
    id: remove.name, title: "Remove bookmark", effect: "change",
    input: { type: "object", properties: { id: { type: "string", format: "uuid" } }, required: ["id"] },
    run: (input) => request(remove.name, input),
  });
}
