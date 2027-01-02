import {
  Button, Column, Divider, Row, Switch, Text, TextField, openPage, request, toast,
  useEffect, useMemo, useRef, useState, type HexuUi, type Node, type PlaceProps,
} from "hexu/plugin";
import type { Configuration, Entry, RunPoint, RunSummary } from "./server/experiments";
import {
  buildDeclarativeSpecs, exportCsv, exportJsonl, formatDuration, formatNumber,
  type AnalyticsTab, type XAxisMode,
} from "./shared/analytics";
import {
  renderHistogramSvg, renderLinePlotSvg, renderMultiRunSvg, renderParetoScatterSvg,
  renderWaterfallSvg,
} from "./shared/svg";

interface Status {
  configuration: Configuration | null;
  active: boolean;
  busy: boolean;
  baseline: Entry | null;
  best: Entry | null;
  iterations: number;
  total: number;
  entries: Entry[];
  all_points?: RunPoint[];
  runs?: RunSummary[];
}

const defaults: Configuration = {
  goal: "", command: "", extraction: "regex", selector: "", direction: "minimize", budget: 20,
};

/** Emits a native `hexu.ui.elements@1` declarative node directly to `hexu-ui`. */
function nativeElement(spec: Record<string, unknown>): Node {
  return spec as unknown as Node;
}

function ExperimentsPage({ workspaceId, theme }: PlaceProps) {
  const [state, setState] = useState<Status | null>(null);
  const [config, setConfig] = useState(defaults);
  const [budget, setBudget] = useState("20");
  const [offset, setOffset] = useState<number | null>(null);
  const [selected, setSelected] = useState<Entry | null>(null);
  const [editing, setEditing] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [tab, setTab] = useState<AnalyticsTab>("curve");
  const [xAxis, setXAxis] = useState<XAxisMode>("iteration");
  const [logScale, setLogScale] = useState(false);
  const [emaAlpha, setEmaAlpha] = useState(0);
  const [showFrontier, setShowFrontier] = useState(true);
  const [paretoXKey, setParetoXKey] = useState("duration_s");
  const [exportPreview, setExportPreview] = useState<{ label: string; content: string } | null>(null);

  const active = useRef(false);
  const scope = { workspaceId };

  const load = async (page: number | null) => {
    const snapshot = await request<Status>(
      page === null ? "autoresearch.status" : "autoresearch.ledger",
      page === null ? scope : { ...scope, offset: page },
    );
    setState(snapshot);
    setOffset(page);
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

  const allPoints: RunPoint[] = useMemo(() => {
    if (!state) return [];
    if (state.all_points && state.all_points.length > 0) return state.all_points;
    return state.entries.map((e) => ({
      iteration: e.iteration,
      metric: e.metric,
      delta: e.delta,
      decision: e.decision,
      duration_ms: e.duration_ms,
      timestamp_ms: e.timestamp_ms,
      commit: e.commit,
      hypothesis: e.hypothesis,
      secondary_metrics: e.secondary_metrics,
    }));
  }, [state]);

  const runs: RunSummary[] = useMemo(() => {
    if (!state) return [];
    if (state.runs && state.runs.length > 0) return state.runs;
    if (allPoints.length === 0) return [];
    return [{
      run_id: 1,
      goal: state.configuration?.goal ?? "Active run",
      direction: state.configuration?.direction ?? "minimize",
      started_at_ms: allPoints[0]?.timestamp_ms ?? null,
      baseline_metric: state.baseline?.metric ?? null,
      best_metric: state.best?.metric ?? null,
      iterations: state.iterations,
      points: allPoints,
    }];
  }, [state, allPoints]);

  const specs = useMemo(() => buildDeclarativeSpecs({
    points: allPoints,
    runs,
    baseline: state?.baseline ?? null,
    best: state?.best ?? null,
    config: state?.configuration ?? null,
    iterations: state?.iterations ?? 0,
    xAxis,
    logScale,
    emaAlpha,
    showFrontier,
    paretoXKey,
    selectedIteration: selected?.iteration ?? null,
  }), [allPoints, runs, state, xAxis, logScale, emaAlpha, showFrontier, paretoXKey, selected]);

  const direction = state?.configuration?.direction ?? "minimize";
  const blocked = busy || !!state?.busy;
  const cardStyle = {
    padding: 12,
    gap: 6,
    backgroundColor: theme.colors.surface1,
    borderColor: theme.colors.border,
    borderWidth: 1,
    borderRadius: 10,
  };

  const activeSvg = () => {
    if (tab === "waterfall") return renderWaterfallSvg({ points: allPoints, direction });
    if (tab === "pareto") return renderParetoScatterSvg({ points: allPoints, direction, xKey: paretoXKey });
    if (tab === "distribution") {
      return renderHistogramSvg({
        values: allPoints.map((p) => p.duration_ms),
        unit: "ms",
        title: "Benchmark Duration Distribution",
      });
    }
    if (tab === "runs") return renderMultiRunSvg({ runs, logScale });
    return renderLinePlotSvg({
      points: allPoints,
      direction,
      baseline: state?.baseline?.metric ?? null,
      xAxis,
      logScale,
      emaAlpha,
      showFrontier,
      title: state?.configuration?.goal ?? "Optimization Trajectory",
      yLabel: state?.configuration?.selector,
    });
  };

  const cycleEma = () => {
    setEmaAlpha((cur) => cur <= 0 ? 0.3 : cur < 0.55 ? 0.6 : 0);
  };

  const secondaryKeys = specs.summary.secondaryMetricKeys;

  return <Column style={{ padding: 16, gap: 12 }}>
    <Row style={{ gap: 8, flexWrap: "wrap" }}>
      <Text bold style={{ fontSize: 19 }}>Autoresearch</Text>
      <Text muted>Scientific Experiment Dashboard</Text>
      <Button label="Refresh" disabled={busy} onPress={() => operation(() => load(offset))} />
      {state?.baseline ? <Button label="Export SVG" onPress={() => {
        setExportPreview({ label: "SVG Chart", content: activeSvg() });
        toast("Generated publication SVG");
      }} /> : null}
      {state?.baseline ? <Button label="Export CSV" onPress={() => {
        setExportPreview({ label: "Ledger CSV", content: exportCsv(allPoints) });
        toast("Generated CSV ledger");
      }} /> : null}
      {state?.baseline ? <Button label="Export JSONL" onPress={() => {
        setExportPreview({ label: "Ledger JSONL", content: exportJsonl(allPoints) });
        toast("Generated JSONL ledger");
      }} /> : null}
    </Row>

    {error ? nativeElement({
      kind: "callout",
      tone: "danger",
      title: "Experiment error",
      body: error,
    }) : null}

    {state?.configuration && !editing ? <Column style={cardStyle}>
      <Row style={{ gap: 8, flexWrap: "wrap" }}>
        <Text bold style={{ fontSize: 15 }}>{state.configuration.goal}</Text>
        <Text muted>
          {state.busy ? "Benchmarking" : state.active ? "Running" : state.baseline?.decision === "error" ? "Baseline failed" : state.baseline ? "Run finished" : "Ready"}
          {" · "}{state.iterations} / {state.configuration.budget} iterations · {state.configuration.direction}
        </Text>
      </Row>
      <Row style={{ gap: 8, flexWrap: "wrap" }}>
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

    {editing ? <Column style={cardStyle}>
      <Text bold>Configure Benchmark</Text>
      <TextField value={config.goal} placeholder="Experiment goal (e.g. Reduce validation loss)" onChange={(goal) => setConfig({ ...config, goal })} />
      <TextField value={config.command} placeholder="Benchmark shell command" onChange={(command) => setConfig({ ...config, command })} />
      <Text muted>The command runs as the host user in a detached checkout of each commit.</Text>
      <Switch label="Read a JSON key from stdout (captures secondary metrics for Pareto scatter)" value={config.extraction === "json"}
        onChange={(on) => setConfig({ ...config, extraction: on ? "json" : "regex" })} />
      <TextField value={config.selector} placeholder={config.extraction === "json" ? "Primary JSON metric key" : "Regex with numeric capture group"}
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

    {state?.baseline ? <Column style={{ gap: 12 }}>
      {/* Hero KPI Strip (native GPU MetricGrid + Sparkline) */}
      {nativeElement(specs.metricGrid)}
      {specs.diffStrip ? nativeElement(specs.diffStrip) : null}

      {/* Analytical View Switcher + Chart Controls */}
      <Row style={{ gap: 6, flexWrap: "wrap" }}>
        <Button label={tab === "curve" ? "[Trajectory]" : "Trajectory"} onPress={() => setTab("curve")} />
        <Button label={tab === "waterfall" ? "[Waterfall]" : "Waterfall"} onPress={() => setTab("waterfall")} />
        <Button label={tab === "pareto" ? "[Pareto Scatter]" : "Pareto Scatter"} onPress={() => setTab("pareto")} />
        <Button label={tab === "distribution" ? "[Distribution]" : "Distribution"} onPress={() => setTab("distribution")} />
        <Button label={tab === "runs" ? `[Multi-Run (${runs.length})]` : `Multi-Run (${runs.length})`} onPress={() => setTab("runs")} />
      </Row>

      {tab === "curve" ? <Column style={{ gap: 8 }}>
        <Row style={{ gap: 6, flexWrap: "wrap" }}>
          <Button label={xAxis === "iteration" ? "X: Iteration" : "X: Wall-Clock"} onPress={() => setXAxis((m) => m === "iteration" ? "elapsed" : "iteration")} />
          <Button label={logScale ? "Y: Log10" : "Y: Linear"} onPress={() => setLogScale((v) => !v)} />
          <Button label={emaAlpha > 0 ? `EMA: ${emaAlpha.toFixed(1)}` : "EMA: Off"} onPress={cycleEma} />
          <Button label={showFrontier ? "Frontier: On" : "Frontier: Off"} onPress={() => setShowFrontier((v) => !v)} />
        </Row>
        {nativeElement(specs.linePlot)}
      </Column> : null}

      {tab === "waterfall" ? nativeElement(specs.waterfallChart) : null}

      {tab === "pareto" ? <Column style={{ gap: 8 }}>
        {secondaryKeys.length > 0 ? <Row style={{ gap: 6, flexWrap: "wrap" }}>
          <Text muted>X-axis:</Text>
          <Button label={paretoXKey === "duration_s" ? "[Duration s]" : "Duration s"} onPress={() => setParetoXKey("duration_s")} />
          {secondaryKeys.map((k) => <Button key={k} label={paretoXKey === k ? `[${k}]` : k} onPress={() => setParetoXKey(k)} />)}
        </Row> : null}
        {nativeElement(specs.paretoScatter)}
      </Column> : null}

      {tab === "distribution" ? nativeElement(specs.durationHistogram) : null}
      {tab === "runs" ? nativeElement(specs.multiRunOverlay) : null}

      {exportPreview ? <Column style={cardStyle}>
        <Row style={{ gap: 8 }}>
          <Text bold>{exportPreview.label} ({exportPreview.content.length} chars)</Text>
          <Button label="Close export" onPress={() => setExportPreview(null)} />
        </Row>
        <TextField value={exportPreview.content} multiline onChange={() => {}} />
      </Column> : null}

      <Divider />

      {/* Interactive Experiment Ledger */}
      <Text bold style={{ fontSize: 15 }}>Experiment Ledger</Text>
      <Column style={{ gap: 6 }}>
        {state.entries.map((entry) => {
          const isSelected = selected?.iteration === entry.iteration;
          const color = entry.decision === "keep"
            ? theme.colors.statusSuccess
            : entry.decision === "error"
              ? theme.colors.statusDanger
              : theme.colors.foregroundMuted;
          return <Row key={entry.iteration} style={{
            gap: 8,
            padding: 6,
            borderRadius: 6,
            backgroundColor: isSelected ? theme.colors.surface2 : theme.colors.surface1,
          }}>
            <Button label={"#" + entry.iteration} onPress={() => setSelected(entry)} />
            <Text bold style={{ color }}>{entry.decision}</Text>
            <Text style={{ mono: 1 }}>{entry.metric != null ? formatNumber(entry.metric) : "No metric"}</Text>
            <Text muted style={{ mono: 1 }}>
              {entry.delta != null ? "(" + (entry.delta > 0 ? "+" : "") + formatNumber(entry.delta) + ")" : ""}
            </Text>
            <Text muted style={{ mono: 1 }}>{formatDuration(entry.duration_ms)}</Text>
            <Text muted>{entry.hypothesis}</Text>
          </Row>;
        })}
      </Column>

      {state.total > 20 ? <Row style={{ gap: 8 }}>
        <Button label="Earlier" disabled={busy || (offset ?? state.total - 20) === 0}
          onPress={() => operation(() => load(Math.max(0, (offset ?? state.total - 20) - 20)))} />
        <Button label="Later" disabled={busy || offset === null || offset + 20 >= state.total}
          onPress={() => operation(() => load(Math.min(state.total - 20, (offset ?? 0) + 20)))} />
        <Button label="Latest" disabled={busy || offset === null} onPress={() => operation(() => load(null))} />
      </Row> : null}

      {selected ? <Column style={cardStyle}>
        <Row style={{ gap: 8, flexWrap: "wrap" }}>
          <Text bold>Iteration #{selected.iteration} · {selected.decision.toUpperCase()}</Text>
          <Text muted>{formatDuration(selected.duration_ms)} · {selected.commit.slice(0, 12)}</Text>
          <Button label="Close details" onPress={() => setSelected(null)} />
        </Row>
        <Text>{selected.hypothesis}</Text>
        {nativeElement({
          kind: "key_value_grid",
          columns: 4,
          items: [
            { key: "Metric", value: formatNumber(selected.metric), mono: true },
            { key: "Delta", value: selected.delta != null ? (selected.delta > 0 ? "+" : "") + formatNumber(selected.delta) : "-", mono: true },
            { key: "Duration", value: formatDuration(selected.duration_ms), mono: true },
            { key: "Commit", value: selected.commit.slice(0, 12), mono: true },
          ],
        })}
        {selected.stdout_tail ? <Column style={{ gap: 2 }}>
          <Text muted>stdout tail</Text>
          <Text style={{ mono: 1 }}>{selected.stdout_tail}</Text>
        </Column> : null}
        {selected.stderr_tail ? <Column style={{ gap: 2 }}>
          <Text muted>stderr tail</Text>
          <Text style={{ color: theme.colors.statusDanger, mono: 1 }}>{selected.stderr_tail}</Text>
        </Column> : null}
      </Column> : null}
    </Column> : null}
  </Column>;
}

function Page(props: PlaceProps) {
  return props.workspaceId
    ? <ExperimentsPage key={props.workspaceId} {...props} />
    : <Text>Select a workspace.</Text>;
}

export default function contribute(ui: HexuUi) {
  ui.page({ id: "experiments", title: "Autoresearch", icon: "FlaskConical", Component: Page });
  ui.action({ id: "autoresearch.open", title: "Open Autoresearch", slash: "autoresearch", run: () => openPage("experiments") });
}
