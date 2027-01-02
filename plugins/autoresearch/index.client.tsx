import {
  Button, Column, Divider, Row, Switch, Text, TextField, openPage, request,
  useEffect, useRef, useState, type HexuUi, type PlaceProps,
} from "hexu/plugin";
import type { Configuration, Entry } from "./server/experiments";

interface Status {
  configuration: Configuration | null;
  active: boolean;
  busy: boolean;
  baseline: Entry | null;
  best: Entry | null;
  iterations: number;
  total: number;
  entries: Entry[];
}

const defaults: Configuration = {
  goal: "", command: "", extraction: "regex", selector: "", direction: "minimize", budget: 10,
};
const value = (metric: number | null | undefined) => metric == null ? "Pending" : String(metric);

function trend(entries: Entry[]) {
  const metrics = entries.flatMap((entry) => entry.metric === null ? [] : [entry.metric]);
  if (metrics.length < 2) return "";
  const scale = Math.max(1, ...metrics.map((metric) => Math.abs(metric)));
  const scaled = metrics.map((metric) => metric / scale);
  const low = Math.min(...scaled);
  const range = Math.max(...scaled) - low;
  const levels = "▁▂▃▄▅▆▇█";
  return scaled.map((metric) => levels[range === 0 ? 3 : Math.round(7 * (metric - low) / range)]).join("");
}

function ExperimentsPage({ workspaceId, theme }: PlaceProps) {
  const [state, setState] = useState<Status | null>(null);
  const [config, setConfig] = useState(defaults);
  const [budget, setBudget] = useState("10");
  const [offset, setOffset] = useState<number | null>(null);
  const [selected, setSelected] = useState<Entry | null>(null);
  const [editing, setEditing] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const active = useRef(false);
  const scope = { workspaceId };
  const load = async (page: number | null) => {
    const snapshot = await request<Status>(page === null ? "autoresearch.status" : "autoresearch.ledger",
      page === null ? scope : { ...scope, offset: page });
    setState(snapshot);
    setOffset(page);
    setSelected(null);
    return snapshot;
  };
  const operation = async (run: () => Promise<unknown>) => {
    if (active.current) return;
    active.current = true;
    setBusy(true);
    setError("");
    try {
      await run();
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      active.current = false;
      setBusy(false);
    }
  };
  const prepare = (saved: Configuration | null) => {
    setConfig(saved ?? defaults);
    setBudget(String(saved?.budget ?? defaults.budget));
    setEditing(true);
  };
  useEffect(() => {
    void operation(async () => {
      const snapshot = await load(null);
      if (!snapshot.configuration) prepare(null);
    });
  }, []);

  const card = { padding: 12, gap: 4, backgroundColor: theme.colors.surface1, borderRadius: 8 };
  const blocked = busy || !!state?.busy;
  const sparkline = state ? trend(state.entries) : "";
  return <Column style={{ padding: 16, gap: 12 }}>
    <Row style={{ gap: 8 }}>
      <Text bold>Autoresearch</Text>
      <Button label="Refresh" disabled={busy} onPress={() => operation(() => load(offset))} />
    </Row>
    {error ? <Text style={{ color: theme.colors.statusDanger }}>{error}</Text> : null}
    {state?.configuration && !editing ? <Column style={{ gap: 8 }}>
      <Text bold>{state.configuration.goal}</Text>
      <Text muted>{state.busy ? "Benchmarking" : state.active ? "Running" : state.baseline?.decision === "error" ? "Baseline failed" : state.baseline ? "Run finished" : "Ready"} · {state.iterations} / {state.configuration.budget} iterations · {state.configuration.direction}</Text>
      <Row style={{ gap: 8 }}>
        <Button label="Configure" disabled={blocked || state.active} onPress={() => prepare(state.configuration)} />
        <Button label="Run baseline" disabled={blocked || state.active} onPress={() => operation(async () => {
          try { await request("autoresearch.start", scope); } finally { await load(null); }
        })} />
        <Button label="Stop run" disabled={blocked || !state.active} onPress={() => operation(async () => {
          await request("autoresearch.stop", scope);
          await load(null);
        })} />
      </Row>
    </Column> : null}
    {editing ? <Column style={{ gap: 6 }}>
      <TextField value={config.goal} placeholder="Experiment goal" onChange={(goal) => setConfig({ ...config, goal })} />
      <TextField value={config.command} placeholder="Benchmark shell command" onChange={(command) => setConfig({ ...config, command })} />
      <Text muted>The command runs as the host user in a detached checkout of each commit.</Text>
      <Switch label="Read a JSON key from stdout" value={config.extraction === "json"}
        onChange={(on) => setConfig({ ...config, extraction: on ? "json" : "regex" })} />
      <TextField value={config.selector} placeholder={config.extraction === "json" ? "JSON key" : "Regex with numeric capture group"}
        onChange={(selector) => setConfig({ ...config, selector })} />
      <Switch label="Maximize metric" value={config.direction === "maximize"}
        onChange={(on) => setConfig({ ...config, direction: on ? "maximize" : "minimize" })} />
      <TextField value={budget} placeholder="Iteration budget (1 to 200)" onChange={setBudget} />
      <Row style={{ gap: 8 }}>
        <Button label="Save benchmark" disabled={blocked || !config.goal.trim() || !config.command.trim() || !config.selector}
          onPress={() => operation(async () => {
            const snapshot = await request<Status>("autoresearch.configure", {
              ...scope, configuration: { ...config, budget: Number(budget) },
            });
            setState(snapshot);
            setOffset(null);
            setEditing(false);
          })} />
        {state?.configuration ? <Button label="Cancel" onPress={() => setEditing(false)} /> : null}
      </Row>
    </Column> : null}
    {state?.baseline ? <Column style={{ gap: 8 }}>
      <Row style={{ gap: 8 }}>
        <Column style={card}><Text muted>Baseline</Text><Text bold>{value(state.baseline.metric)}</Text></Column>
        <Column style={card}><Text muted>Best metric</Text><Text bold>{value(state.best?.metric)}</Text></Column>
      </Row>
      <Divider />
      {sparkline ? <Row style={card}>
        <Text muted>Metric trend</Text>
        <Text style={{ color: theme.colors.accent }}>{sparkline}</Text>
      </Row> : null}
      <Text bold>Experiment ledger</Text>
      {state.entries.map((entry) => <Row key={entry.iteration} style={{ gap: 8 }}>
        <Button label={"#" + entry.iteration} onPress={() => setSelected(entry)} />
        <Text bold>{entry.decision}</Text>
        <Text>{entry.metric ?? "No metric"}{entry.delta != null ? " (" + (entry.delta > 0 ? "+" : "") + entry.delta + ")" : ""}</Text>
        <Text muted>{entry.hypothesis}</Text>
      </Row>)}
      {state.total > 20 ? <Row style={{ gap: 8 }}>
        <Button label="Earlier" disabled={busy || (offset ?? state.total - 20) === 0}
          onPress={() => operation(() => load(Math.max(0, (offset ?? state.total - 20) - 20)))} />
        <Button label="Later" disabled={busy || offset === null || offset + 20 >= state.total}
          onPress={() => operation(() => load(Math.min(state.total - 20, (offset ?? 0) + 20)))} />
        <Button label="Latest" disabled={busy || offset === null} onPress={() => operation(() => load(null))} />
      </Row> : null}
      {selected ? <Column style={card}>
        <Text bold>Iteration {selected.iteration} · {selected.duration_ms} ms</Text>
        <Text>{selected.commit}</Text>
        {selected.stdout_tail ? <Text>{selected.stdout_tail}</Text> : null}
        {selected.stderr_tail ? <Text>{selected.stderr_tail}</Text> : null}
        <Button label="Close details" onPress={() => setSelected(null)} />
      </Column> : null}
    </Column> : null}
  </Column>;
}

function Page(props: PlaceProps) {
  return props.workspaceId ? <ExperimentsPage key={props.workspaceId} {...props} /> : <Text>Select a workspace.</Text>;
}

export default function contribute(ui: HexuUi) {
  ui.page({ id: "experiments", title: "Autoresearch", icon: "FlaskConical", Component: Page });
  ui.action({ id: "autoresearch.open", title: "Open Autoresearch", slash: "autoresearch", run: () => openPage("experiments") });
}
