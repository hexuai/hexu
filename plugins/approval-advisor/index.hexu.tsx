import {
  Button, Column, Row, Switch, Text, TextField, openPage, request, useEffect, useRef, useState,
  type HexuUi, type PlaceProps,
} from "hexu/plugin";

interface Values { loopThreshold: number; postTurnCritique: boolean }
type Preferences = { status: "ready" | "saved"; values: Values; revision: string }
  | { status: "invalid" | "conflict"; error: string; revision: string };

function Settings() {
  const [settings, setSettings] = useState<Preferences | null>(null);
  const [threshold, setThreshold] = useState("4");
  const [critique, setCritique] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const active = useRef(false);
  const run = async (save: boolean) => {
    if (active.current) return;
    active.current = true;
    setBusy(true);
    setError("");
    try {
      const result = save && settings
        ? await request<Preferences>("settings.approval-advisor.write", {
          revision: settings.revision, values: { loopThreshold: Number(threshold), postTurnCritique: critique },
        })
        : await request<Preferences>("settings.approval-advisor.read");
      setSettings(result);
      if ("values" in result) {
        setThreshold(String(result.values.loopThreshold));
        setCritique(result.values.postTurnCritique);
      } else setError(result.error);
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      setBusy(false);
      active.current = false;
    }
  };
  useEffect(() => { void run(false); }, []);
  const valid = /^\d+$/.test(threshold) && Number(threshold) >= 3 && Number(threshold) <= 12;
  return <Column style={{ padding: 16, gap: 8 }}>
    <Text bold>Approval Advisor</Text>
    <Text>Consecutive failing calls before a loop warning (3 to 12)</Text>
    <TextField value={threshold} onChange={setThreshold} />
    <Switch label="Enable post-turn critique" value={critique} disabled={busy} onChange={setCritique} />
    <Text muted>Review completed turns for failed or missing verification after edits.</Text>
    {error ? <Text>{error}</Text> : null}
    <Row style={{ gap: 8 }}>
      <Button label="Save settings" disabled={busy || !valid || !settings || !("values" in settings)} onPress={() => run(true)} />
      <Button label="Reload" disabled={busy} onPress={() => run(false)} />
    </Row>
  </Column>;
}

function Notes({ agentId }: { agentId: string }) {
  const [notes, setNotes] = useState<{ id: string; title: string; text: string }[] | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const load = async () => {
    setBusy(true);
    setError("");
    try {
      const result = await request<{ notes: { id: string; title: string; text: string }[] }>(
        "approval-advisor.advisories", { agentId },
      );
      setNotes(result.notes);
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      setBusy(false);
    }
  };
  useEffect(() => { void load(); }, []);
  return <Column style={{ padding: 16, gap: 8 }}>
    <Row style={{ gap: 8 }}>
      <Text bold>Recent advisories</Text>
      <Button label="Refresh" disabled={busy} onPress={load} />
    </Row>
    {error ? <Text>{error}</Text> : null}
    {notes?.length === 0 ? <Text muted>No recent advisories.</Text> : null}
    {notes?.map((note) => <Column key={note.id} style={{ gap: 4 }}>
      <Text bold>{note.title}</Text>
      <Text>{note.text}</Text>
    </Column>)}
  </Column>;
}

function Page({ agentId }: PlaceProps) {
  return agentId ? <Notes key={agentId} agentId={agentId} /> : <Text>Select an agent to see recent advisories.</Text>;
}

export default function contribute(ui: HexuUi) {
  ui.settingsPage({ id: "preferences", title: "Approval Advisor", Component: Settings });
  ui.page({ id: "advisories", title: "Approval Advisor", icon: "ShieldCheck", Component: Page });
  ui.action({ id: "advisories.open", title: "Open Approval Advisor", run: () => openPage("advisories") });
}
