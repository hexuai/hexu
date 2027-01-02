import type { PluginClientContext, PluginSurfaceProps } from "@getpaseo/plugin/client";
import { SidebarRow } from "@getpaseo/plugin/client/ui";
import React, { useEffect, useMemo, useRef, useState } from "react";
import { Pressable, ScrollView, Switch, Text, TextInput, View } from "react-native";
import type { Configuration, Entry, RunPoint, RunSummary } from "./server/experiments";
import {
  buildDeclarativeSpecs, computeSummary, exportCsv, exportJsonl, formatDuration,
  formatImprovementBadge, formatNumber, type AnalyticsTab, type XAxisMode,
} from "./shared/analytics";
import {
  DARK_SVG_THEME, renderHistogramSvg, renderLinePlotSvg, renderMultiRunSvg,
  renderParetoScatterSvg, renderWaterfallSvg, type SvgTheme,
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

function triggerWebDownload(filename: string, content: string, mime: string): boolean {
  if (typeof document === "undefined" || typeof Blob === "undefined" || typeof URL === "undefined") {
    return false;
  }
  try {
    const blob = new Blob([content], { type: mime });
    const href = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = href;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    URL.revokeObjectURL(href);
    return true;
  } catch {
    return false;
  }
}

function SvgChartView({ svg, label }: { svg: string; label: string }) {
  if (typeof document !== "undefined") {
    return React.createElement("div", {
      "aria-label": label,
      style: { width: "100%", overflowX: "auto" },
      dangerouslySetInnerHTML: { __html: svg },
    });
  }
  return <View style={{ padding: 12 }}><Text>{label} (SVG ready for export)</Text></View>;
}

function ExperimentsClientPage({ workspaceId, theme, rpc }: PluginSurfaceProps & {
  rpc?: <T>(method: string, input: Record<string, unknown>) => Promise<T>;
}) {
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
  const [exportNotice, setExportNotice] = useState("");
  const active = useRef(false);

  const callRpc = async <T,>(method: string, input: Record<string, unknown>): Promise<T> => {
    if (rpc) return rpc<T>(method, input);
    throw new Error("RPC bridge unavailable");
  };

  const scope = { workspaceId: workspaceId ?? "" };
  const load = async (page: number | null) => {
    const snapshot = await callRpc<Status>(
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

  useEffect(() => {
    if (!workspaceId) return;
    void operation(async () => {
      const snap = await load(null);
      if (!snap.configuration) {
        setConfig(defaults);
        setBudget(String(defaults.budget));
        setEditing(true);
      }
    });
  }, [workspaceId]);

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

  const direction = state?.configuration?.direction ?? "minimize";
  const summary = useMemo(
    () => computeSummary(allPoints, state?.baseline ?? null, state?.best ?? null, state?.configuration ?? null, state?.iterations ?? 0),
    [allPoints, state],
  );
  const improvement = useMemo(() => formatImprovementBadge(summary, direction), [summary, direction]);

  // Keep additive declarative spec available for hosts that inspect or upgrade chart trees.
  const declarativeSpecs = useMemo(() => buildDeclarativeSpecs({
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

  const svgTheme: SvgTheme = useMemo(() => ({
    bg: theme.colors.surface1 || DARK_SVG_THEME.bg,
    plotBg: theme.colors.surface0 || DARK_SVG_THEME.plotBg,
    grid: theme.colors.border || DARK_SVG_THEME.grid,
    border: theme.colors.border || DARK_SVG_THEME.border,
    text: theme.colors.foreground || DARK_SVG_THEME.text,
    muted: theme.colors.foregroundMuted || DARK_SVG_THEME.muted,
    accent: theme.colors.accent || DARK_SVG_THEME.accent,
    success: theme.colors.statusSuccess || DARK_SVG_THEME.success,
    warning: theme.colors.statusWarning || DARK_SVG_THEME.warning,
    danger: theme.colors.statusDanger || DARK_SVG_THEME.danger,
  }), [theme]);

  const activeSvg = useMemo(() => {
    if (tab === "waterfall") return renderWaterfallSvg({ points: allPoints, direction, theme: svgTheme });
    if (tab === "pareto") return renderParetoScatterSvg({ points: allPoints, direction, xKey: paretoXKey, theme: svgTheme });
    if (tab === "distribution") {
      return renderHistogramSvg({
        values: allPoints.map((p) => p.duration_ms),
        unit: "ms",
        title: "Benchmark Duration Distribution",
        theme: svgTheme,
      });
    }
    if (tab === "runs") return renderMultiRunSvg({ runs, logScale, theme: svgTheme });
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
      theme: svgTheme,
    });
  }, [tab, allPoints, direction, svgTheme, paretoXKey, runs, logScale, state, xAxis, emaAlpha, showFrontier]);

  const fg = { color: theme.colors.foreground };
  const muted = { color: theme.colors.foregroundMuted };
  const card = {
    backgroundColor: theme.colors.surface1,
    borderColor: theme.colors.border,
    borderWidth: 1,
    borderRadius: 10,
    padding: 12,
    gap: 6,
  };
  const btn = (activeBtn = false) => ({
    paddingHorizontal: 10,
    paddingVertical: 6,
    borderRadius: 6,
    borderWidth: 1,
    borderColor: activeBtn ? theme.colors.accent : theme.colors.border,
    backgroundColor: activeBtn ? theme.colors.surface2 : theme.colors.surface1,
  });

  if (!workspaceId) {
    return <View style={{ padding: 16 }}><Text style={fg}>Select a workspace.</Text></View>;
  }

  return <ScrollView contentContainerStyle={{ padding: 16, gap: 12 }}>
    <View style={{ flexDirection: "row", alignItems: "center", flexWrap: "wrap", gap: 8 }}>
      <Text style={{ ...fg, fontSize: 19, fontWeight: "700" }}>Autoresearch</Text>
      <Text style={muted}>Scientific Experiment Dashboard</Text>
      <Pressable style={btn()} disabled={busy} onPress={() => void operation(() => load(offset))}>
        <Text style={fg}>Refresh</Text>
      </Pressable>
      {state?.baseline ? <Pressable style={btn()} onPress={() => {
        const ok = triggerWebDownload(`autoresearch-${tab}.svg`, activeSvg, "image/svg+xml");
        setExportNotice(ok ? "Downloaded SVG chart." : "SVG chart generated.");
      }}><Text style={fg}>Export SVG</Text></Pressable> : null}
      {state?.baseline ? <Pressable style={btn()} onPress={() => {
        const ok = triggerWebDownload("autoresearch-ledger.csv", exportCsv(allPoints), "text/csv");
        setExportNotice(ok ? "Downloaded CSV ledger." : "CSV ledger generated.");
      }}><Text style={fg}>Export CSV</Text></Pressable> : null}
      {state?.baseline ? <Pressable style={btn()} onPress={() => {
        const ok = triggerWebDownload("autoresearch-ledger.jsonl", exportJsonl(allPoints), "application/x-ndjson");
        setExportNotice(ok ? "Downloaded JSONL ledger." : "JSONL ledger generated.");
      }}><Text style={fg}>Export JSONL</Text></Pressable> : null}
    </View>

    {exportNotice ? <Text style={{ color: theme.colors.accent }}>{exportNotice}</Text> : null}
    {error ? <Text style={{ color: theme.colors.statusDanger }}>{error}</Text> : null}

    {state?.configuration && !editing ? <View style={card}>
      <Text style={{ ...fg, fontSize: 15, fontWeight: "600" }}>{state.configuration.goal}</Text>
      <Text style={muted}>
        {state.busy ? "Benchmarking" : state.active ? "Running" : state.baseline ? "Run finished" : "Ready"}
        {" · "}{state.iterations} / {state.configuration.budget} iterations · {state.configuration.direction}
      </Text>
      <View style={{ flexDirection: "row", gap: 8, flexWrap: "wrap" }}>
        <Pressable style={btn()} disabled={busy || state.active} onPress={() => {
          setConfig(state.configuration ?? defaults);
          setBudget(String(state.configuration?.budget ?? 20));
          setEditing(true);
        }}><Text style={fg}>Configure</Text></Pressable>
        <Pressable style={btn()} disabled={busy || state.active} onPress={() => void operation(async () => {
          try { await callRpc("autoresearch.start", scope); } finally { await load(null); }
        })}><Text style={fg}>Run baseline</Text></Pressable>
        <Pressable style={btn()} disabled={busy || !state.active} onPress={() => void operation(async () => {
          await callRpc("autoresearch.stop", scope);
          await load(null);
        })}><Text style={fg}>Stop run</Text></Pressable>
      </View>
    </View> : null}

    {editing ? <View style={card}>
      <Text style={{ ...fg, fontWeight: "600" }}>Configure Benchmark</Text>
      <TextInput style={{ ...fg, padding: 8, borderWidth: 1, borderColor: theme.colors.border, borderRadius: 6 }}
        value={config.goal} placeholder="Experiment goal" placeholderTextColor={theme.colors.foregroundMuted}
        onChangeText={(goal) => setConfig({ ...config, goal })} />
      <TextInput style={{ ...fg, padding: 8, borderWidth: 1, borderColor: theme.colors.border, borderRadius: 6 }}
        value={config.command} placeholder="Benchmark shell command" placeholderTextColor={theme.colors.foregroundMuted}
        onChangeText={(command) => setConfig({ ...config, command })} />
      <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
        <Switch value={config.extraction === "json"} onValueChange={(on) => setConfig({ ...config, extraction: on ? "json" : "regex" })} />
        <Text style={fg}>Extract JSON key from stdout</Text>
      </View>
      <TextInput style={{ ...fg, padding: 8, borderWidth: 1, borderColor: theme.colors.border, borderRadius: 6 }}
        value={config.selector} placeholder={config.extraction === "json" ? "JSON key" : "Regex capture group"}
        placeholderTextColor={theme.colors.foregroundMuted} onChangeText={(selector) => setConfig({ ...config, selector })} />
      <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
        <Switch value={config.direction === "maximize"} onValueChange={(on) => setConfig({ ...config, direction: on ? "maximize" : "minimize" })} />
        <Text style={fg}>Maximize metric</Text>
      </View>
      <TextInput style={{ ...fg, padding: 8, borderWidth: 1, borderColor: theme.colors.border, borderRadius: 6 }}
        value={budget} placeholder="Budget (1-200)" placeholderTextColor={theme.colors.foregroundMuted} onChangeText={setBudget} />
      <View style={{ flexDirection: "row", gap: 8 }}>
        <Pressable style={btn(true)} onPress={() => void operation(async () => {
          const snap = await callRpc<Status>("autoresearch.configure", { ...scope, configuration: { ...config, budget: Number(budget) } });
          setState(snap);
          setEditing(false);
        })}><Text style={fg}>Save benchmark</Text></Pressable>
        {state?.configuration ? <Pressable style={btn()} onPress={() => setEditing(false)}><Text style={fg}>Cancel</Text></Pressable> : null}
      </View>
    </View> : null}

    {state?.baseline ? <View style={{ gap: 12 }} data-hexu-elements-count={declarativeSpecs.metricGrid.cards.length}>
      {/* Hero KPI Strip */}
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
        <View style={{ ...card, minWidth: 135, flex: 1 }}>
          <Text style={muted}>Baseline</Text>
          <Text style={{ ...fg, fontSize: 18, fontWeight: "700" }}>{formatNumber(summary.baseline)}</Text>
        </View>
        <View style={{ ...card, minWidth: 135, flex: 1 }}>
          <Text style={muted}>Best Achieved</Text>
          <Text style={{ ...fg, fontSize: 18, fontWeight: "700" }}>{formatNumber(summary.best)}</Text>
          <Text style={{ color: improvement.tone === "success" ? theme.colors.statusSuccess : improvement.tone === "danger" ? theme.colors.statusDanger : theme.colors.foregroundMuted }}>
            {improvement.text}
          </Text>
        </View>
        <View style={{ ...card, minWidth: 135, flex: 1 }}>
          <Text style={muted}>Keep Rate</Text>
          <Text style={{ ...fg, fontSize: 18, fontWeight: "700" }}>
            {summary.keepRatePct === null ? "-" : summary.keepRatePct.toFixed(0) + "%"}
          </Text>
          <Text style={muted}>{summary.keptCount} / {summary.candidateCount} kept</Text>
        </View>
        <View style={{ ...card, minWidth: 135, flex: 1 }}>
          <Text style={muted}>Best Commit</Text>
          <Text style={{ ...fg, fontSize: 16, fontWeight: "700" }}>{summary.bestCommitShort ?? "-"}</Text>
          <Text style={muted}>p50 {formatDuration(summary.medianDurationMs)}</Text>
        </View>
      </View>

      {/* Analytical Tabs */}
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6 }}>
        {(["curve", "waterfall", "pareto", "distribution", "runs"] as AnalyticsTab[]).map((t) => (
          <Pressable key={t} style={btn(tab === t)} onPress={() => setTab(t)}>
            <Text style={fg}>{t === "curve" ? "Trajectory" : t === "waterfall" ? "Waterfall" : t === "pareto" ? "Pareto" : t === "distribution" ? "Distribution" : `Runs (${runs.length})`}</Text>
          </Pressable>
        ))}
      </View>

      {tab === "curve" ? <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6 }}>
        <Pressable style={btn(xAxis === "elapsed")} onPress={() => setXAxis((m) => m === "iteration" ? "elapsed" : "iteration")}>
          <Text style={fg}>{xAxis === "iteration" ? "X: Iteration" : "X: Wall-Clock"}</Text>
        </Pressable>
        <Pressable style={btn(logScale)} onPress={() => setLogScale((v) => !v)}>
          <Text style={fg}>{logScale ? "Y: Log10" : "Y: Linear"}</Text>
        </Pressable>
        <Pressable style={btn(emaAlpha > 0)} onPress={() => setEmaAlpha((v) => v <= 0 ? 0.3 : v < 0.55 ? 0.6 : 0)}>
          <Text style={fg}>{emaAlpha > 0 ? `EMA ${emaAlpha.toFixed(1)}` : "EMA Off"}</Text>
        </Pressable>
        <Pressable style={btn(showFrontier)} onPress={() => setShowFrontier((v) => !v)}>
          <Text style={fg}>{showFrontier ? "Frontier On" : "Frontier Off"}</Text>
        </Pressable>
      </View> : null}

      {tab === "pareto" && summary.secondaryMetricKeys.length > 0 ? <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6 }}>
        <Pressable style={btn(paretoXKey === "duration_s")} onPress={() => setParetoXKey("duration_s")}>
          <Text style={fg}>Duration (s)</Text>
        </Pressable>
        {summary.secondaryMetricKeys.map((k) => (
          <Pressable key={k} style={btn(paretoXKey === k)} onPress={() => setParetoXKey(k)}>
            <Text style={fg}>{k}</Text>
          </Pressable>
        ))}
      </View> : null}

      <SvgChartView svg={activeSvg} label={`Autoresearch ${tab} visualization`} />

      {/* Ledger */}
      <Text style={{ ...fg, fontSize: 15, fontWeight: "600" }}>Experiment Ledger</Text>
      {state.entries.map((entry) => (
        <Pressable key={entry.iteration} style={{ ...card, flexDirection: "row", alignItems: "center", gap: 10 }}
          onPress={() => setSelected(entry)}>
          <Text style={{ ...fg, fontWeight: "700" }}>#{entry.iteration}</Text>
          <Text style={{ color: entry.decision === "keep" ? theme.colors.statusSuccess : entry.decision === "error" ? theme.colors.statusDanger : theme.colors.foregroundMuted, fontWeight: "600" }}>
            {entry.decision}
          </Text>
          <Text style={fg}>{entry.metric != null ? formatNumber(entry.metric) : "No metric"}</Text>
          <Text style={muted}>{formatDuration(entry.duration_ms)}</Text>
          <Text style={muted}>{entry.hypothesis}</Text>
        </Pressable>
      ))}

      {selected ? <View style={card}>
        <Text style={{ ...fg, fontWeight: "700" }}>Iteration #{selected.iteration} · {selected.commit.slice(0, 12)} · {formatDuration(selected.duration_ms)}</Text>
        <Text style={fg}>{selected.hypothesis}</Text>
        {selected.stdout_tail ? <Text style={muted}>{selected.stdout_tail}</Text> : null}
        {selected.stderr_tail ? <Text style={{ color: theme.colors.statusDanger }}>{selected.stderr_tail}</Text> : null}
        <Pressable style={btn()} onPress={() => setSelected(null)}><Text style={fg}>Close details</Text></Pressable>
      </View> : null}
    </View> : null}
  </ScrollView>;
}

export default function contribute(client: PluginClientContext) {
  const removeScreen = client.addScreen({
    id: "experiments",
    title: "Autoresearch",
    Component: (props) => <ExperimentsClientPage {...props} />,
  });
  const removeSidebar = client.addSidebarHeaderItem({
    id: "experiments",
    title: "Autoresearch",
    Component: ({ currentScreen, openScreen }) => (
      <SidebarRow icon="FlaskConical" label="Autoresearch" active={currentScreen?.screenId === "experiments"}
        onPress={() => openScreen({ screenId: "experiments" })} />
    ),
  });
  return () => { removeSidebar(); removeScreen(); };
}
