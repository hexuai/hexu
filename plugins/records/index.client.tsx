import type { PluginClientContext, PluginScreenProps } from "@getpaseo/plugin/client";
import { useEffect, useRef, useState } from "react";
import { ScrollView, Text, TextInput, View } from "react-native";
import { Button, WorkspacePicker, useCall } from "./client/common";
import { statuses, stores, type Entry, type Store, type Summary } from "./shared/model";

const labels = { adrs: "ADRs", rfcs: "RFCs", prds: "PRDs", reports: "Reports" };
const inputStyle = { borderWidth: 1, borderRadius: 6, padding: 8 };
interface Index {
  stores: { store: Store; nextNumber: number; groups: { status: string; records: (Summary & { missing: string[] })[] }[] }[];
}

function StatusForm({ workspaceId, entry, save }: {
  workspaceId: string; entry: Entry; save: (record: Entry) => void;
}) {
  const setStatus = useCall<Entry>("records_status");
  const [status, setChoice] = useState(entry.status);
  const [replacement, setReplacement] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const supersede = entry.store === "adrs" && status === "superseded";
  return <View style={{ gap: 8 }}>
    <Text style={{ fontWeight: "bold" }}>Status</Text>
    <View style={{ flexDirection: "row", gap: 6, flexWrap: "wrap" }}>
      {statuses[entry.store].map((value) => <Button key={value} label={value} selected={value === status}
        disabled={busy} onPress={() => setChoice(value)} />)}
    </View>
    {supersede ? <TextInput accessibilityLabel="Replacement ADR number" placeholder="Replacement ADR number"
      value={replacement} onChangeText={setReplacement} keyboardType="number-pad" style={inputStyle} /> : null}
    {entry.store === "prds" ? <Text>{entry.missing.length
      ? "Needed for Planned: " + entry.missing.join(", ")
      : "Ready for Planned"}</Text> : null}
    {error ? <Text accessibilityRole="alert">{error}</Text> : null}
    <Button label="Save status" disabled={busy || status === entry.status || (supersede && !/^\d+$/.test(replacement))}
      onPress={async () => {
        setBusy(true);
        setError("");
        try {
          save(await setStatus({ workspaceId, store: entry.store, selector: entry.file, revision: entry.revision,
            status, replacement: supersede ? Number(replacement) : undefined }));
        } catch (failure) {
          setError(String(failure));
        } finally {
          setBusy(false);
        }
      }} />
  </View>;
}

function CreateForm({ workspaceId, store, save, close }: {
  workspaceId: string; store: Store; save: (record: Entry) => void; close: () => void;
}) {
  const create = useCall<Entry>("records_create");
  const [title, setTitle] = useState("");
  const [slug, setSlug] = useState("");
  const [body, setBody] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const proposed = title.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^[^a-z]+|-+$/g, "");
  const selectedSlug = slug.trim() || proposed.slice(0, 100).replace(/-$/, "");
  return <View style={{ gap: 8, padding: 12, borderWidth: 1, borderRadius: 8 }}>
    <Text style={{ fontWeight: "bold", fontSize: 17 }}>{"New record · " + labels[store]}</Text>
    <TextInput accessibilityLabel="Title" placeholder="Title" value={title} onChangeText={setTitle} maxLength={200} style={inputStyle} />
    <TextInput accessibilityLabel="Filename slug" placeholder={selectedSlug || "Filename slug"} value={slug}
      onChangeText={setSlug} maxLength={100} style={inputStyle} />
    <TextInput accessibilityLabel="Markdown body" placeholder={store === "adrs" ? "Markdown with a ## Consequences section" : "Markdown body"}
      value={body} onChangeText={setBody} multiline style={{ ...inputStyle, minHeight: 96 }} />
    {error ? <Text accessibilityRole="alert">{error}</Text> : null}
    <View style={{ flexDirection: "row", gap: 8 }}>
      <Button label="Create record" disabled={busy || !title.trim() || !selectedSlug}
        onPress={async () => {
          setBusy(true);
          setError("");
          try { save(await create({ workspaceId, store, title, slug: selectedSlug, body })); }
          catch (failure) { setError(String(failure)); }
          finally { setBusy(false); }
        }} />
      <Button label="Cancel" disabled={busy} onPress={close} />
    </View>
  </View>;
}

function Browser({ workspaceId }: { workspaceId: string }) {
  const list = useCall<Index>("records_list");
  const search = useCall<Index>("records_search");
  const open = useCall<Entry>("records_open");
  const [store, setStore] = useState<Store>("adrs");
  const [query, setQuery] = useState("");
  const [data, setData] = useState<Index | null>(null);
  const [entry, setEntry] = useState<Entry | null>(null);
  const [form, setForm] = useState(false);
  const [error, setError] = useState("");
  const [refresh, setRefresh] = useState(0);
  const openVersion = useRef(0);
  const term = query.trim();
  useEffect(() => {
    let active = true;
    setError("");
    setData(null);
    const pending = term ? search({ workspaceId, query: term }) : list({ workspaceId });
    void pending.then((result) => { if (active) setData(result); })
      .catch((failure) => { if (active) setError(String(failure)); });
    return () => { active = false; };
  }, [term, refresh]);

  function save(record: Entry) {
    setEntry(record);
    setForm(false);
    setRefresh(refresh + 1);
  }
  function choose(record: Summary) {
    const version = ++openVersion.current;
    setError("");
    setForm(false);
    void open({ workspaceId, store: record.store, selector: record.file })
      .then((value) => { if (openVersion.current === version) setEntry(value); })
      .catch((failure) => { if (openVersion.current === version) setError(String(failure)); });
  }

  return <View style={{ gap: 12 }}>
    <TextInput accessibilityLabel="Search all records" placeholder="Search all records" value={query}
      onChangeText={(value) => {
        openVersion.current++;
        setQuery(value);
        setEntry(null);
      }} maxLength={500} style={inputStyle} />
    <View style={{ flexDirection: "row", gap: 6, flexWrap: "wrap" }}>
      {stores.map((item) => <Button key={item} label={labels[item]} selected={!term && store === item}
        onPress={() => {
          openVersion.current++;
          setStore(item);
          setQuery("");
          setEntry(null);
          setForm(false);
        }} />)}
      <Button label="New record" selected={form} onPress={() => {
        openVersion.current++;
        setEntry(null);
        setForm(true);
      }} />
      <Button label="Refresh" onPress={() => {
        openVersion.current++;
        setEntry(null);
        setRefresh(refresh + 1);
      }} />
    </View>
    {error ? <Text accessibilityRole="alert">{error}</Text> : null}
    {form ? <CreateForm key={store} workspaceId={workspaceId} store={store} save={save} close={() => setForm(false)} /> : null}
    {entry && !form ? <View style={{ gap: 10, borderWidth: 1, padding: 12, borderRadius: 8 }}>
      <Text style={{ fontWeight: "bold", fontSize: 17 }}>{entry.title}</Text>
      <Text>{entry.file}</Text>
      <StatusForm key={entry.revision} workspaceId={workspaceId} entry={entry} save={save} />
      <Button label="Close record" onPress={() => { openVersion.current++; setEntry(null); }} />
      <Text selectable>{entry.markdown}</Text>
    </View> : null}
    {!data && !error ? <Text>{term ? "Searching…" : "Loading records…"}</Text> : null}
    {data && term && !data.stores.some((item) => item.groups.length) ? <Text>No matching records.</Text> : null}
    {data?.stores.filter((item) => term ? item.groups.length : item.store === store).map((item) => <View key={item.store} style={{ gap: 8 }}>
      <Text style={{ fontWeight: "bold", fontSize: 17 }}>{labels[item.store] + " · Next #" + item.nextNumber}</Text>
      {!item.groups.length ? <Text>No records yet.</Text> : null}
      {item.groups.map((group) => <View key={group.status} style={{ gap: 6 }}>
        <Text style={{ fontWeight: "bold" }}>{group.status}</Text>
        {group.records.map((record) => <Button key={record.file}
          label={(record.id === null ? "" : "#" + record.id + " ") + record.title +
            (record.store === "prds" && record.status === "draft"
              ? record.missing.length ? " · " + record.missing.length + " sections needed" : " · Ready for Planned"
              : "")}
          selected={entry?.file === record.file && entry?.store === record.store}
          onPress={() => choose(record)} />)}
      </View>)}
    </View>)}
  </View>;
}

function Screen({ params }: PluginScreenProps) {
  const [workspaceId, setWorkspaceId] = useState(params?.workspaceId ?? "");
  return <ScrollView><View style={{ padding: 16, gap: 14 }}>
    <WorkspacePicker value={workspaceId} choose={setWorkspaceId} />
    {workspaceId ? <Browser key={workspaceId} workspaceId={workspaceId} /> : null}
  </View></ScrollView>;
}

export default function contribute(client: PluginClientContext) {
  return client.addScreen({ id: "records", title: "Engineering Records", Component: Screen });
}
