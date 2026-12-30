import { useRpc } from "@getpaseo/plugin/client";
import { useEffect, useState } from "react";
import { Text, View } from "react-native";
import { machinesLoad, type Failure, type Load, type MachineLoad } from "../shared/contracts";
import { type Theme, small, Button, SectionTitle, Note } from "./controls";
import { unreachable } from "./failure-notice";

export function bytes(value: number) {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value >= 10 || unit === 0 ? Math.round(value) : value.toFixed(1)} ${
    units[unit]
  }`;
}

export function Sparkline({ theme, points, memory, limit = 100 }: {
  theme: Theme;
  points: (number | null)[];
  memory: boolean;
  limit?: number;
}) {
  const { colors } = theme;
  const step = 100 / Math.max(1, points.length);
  const ink = memory ? colors.statusSuccess : colors.accent;
  return (
    <View style={{ height: 36, backgroundColor: colors.surface2 }}>
      {[9, 18, 27].map((top) => (
        <View key={top} style={{
          position: "absolute", top, left: 0, right: 0, height: 1,
          backgroundColor: colors.border,
        }} />
      ))}
      {points.map((point, index) => point === null ? null : (
        <View key={"sample" + index} style={{
          position: "absolute", bottom: 0,
          left: `${index * step}%`, width: `${step * 0.85}%`,
          height: Math.max(1, Math.round(Math.min(1, point / limit) * 36)),
          backgroundColor: ink, opacity: index === points.length - 1 ? 1 : 0.65,
        }} />
      ))}
    </View>
  );
}

function LoadChart({
  theme,
  title,
  value,
  detail,
  points,
  limit,
}: {
  theme: Theme;
  title: string;
  value: string;
  detail: string;
  points: (number | null)[];
  /** The value of a full-height bar. */
  limit: number;
}) {
  const { colors } = theme;

  return (
    <View
      accessible
      accessibilityRole="image"
      accessibilityLabel={`${title}: ${value}, ${detail}`}
      style={{
        flex: 1,
        gap: 6,
        padding: 10,
        borderWidth: 1,
        borderColor: colors.border,
        backgroundColor: colors.surface1,
        borderRadius: 8,
      }}
    >
      <SectionTitle theme={theme}>{title}</SectionTitle>
      <Text
        numberOfLines={1}
        style={{
          color: colors.foreground,
          fontSize: (theme.fontSize?.lg ?? 17) + 3,
          fontWeight: "600",
        }}
      >
        {value}
      </Text>
      <Sparkline theme={theme} points={points} limit={limit} memory={title === "Memory"} />
      <Text
        numberOfLines={1}
        style={{ color: colors.foregroundMuted, fontSize: small(theme) }}
      >
        {detail}
      </Text>
    </View>
  );
}

declare const localStorage: {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
};

const pollMs = 2_000;
const liveKey = "sortie.live-stats";
// Native Paseo clients have no localStorage. The choice then lasts until the app closes.
let liveChoice = false;

export function readLive() {
  try {
    return localStorage.getItem(liveKey) === "on";
  } catch {
    return liveChoice;
  }
}

export function writeLive(on: boolean) {
  liveChoice = on;
  try {
    localStorage.setItem(liveKey, on ? "on" : "off");
  } catch {
    // Kept in the variable.
  }
}

type LoadReply = Load & { errors: { id: string; message: string }[] };

/** Asks for the load of the machines while `live`. The server stops measuring when nobody asks. */
export function useLoad(ids: string[], live: boolean) {
  const read = useRpc(machinesLoad);
  const [load, setLoad] = useState<LoadReply | null>(null);
  const [failure, setFailure] = useState<Failure | null>(null);
  const wanted = ids.join(" ");

  useEffect(() => {
    setLoad(null);
    setFailure(null);
    if (!live || !wanted) return;
    let ended = false;
    let asking = false;
    async function ask() {
      if (asking) return;
      asking = true;
      try {
        const reply = await read({ ids: wanted.split(" ") });
        if (ended) return;
        setLoad(reply);
        setFailure(null);
      } catch (error) {
        if (!ended) setFailure(unreachable(error));
      } finally {
        asking = false;
      }
    }
    void ask();
    const timer = setInterval(ask, pollMs);
    return () => {
      ended = true;
      clearInterval(timer);
    };
  }, [wanted, live]);

  return { load, failure };
}

function sum(machines: MachineLoad[], key: Exclude<keyof MachineLoad, "id">) {
  return machines.reduce((total, machine) => total + machine[key], 0);
}

export function LoadOverview({
  theme,
  count,
  live,
  onLive,
  load,
  failure,
}: {
  theme: Theme;
  /** Machines asked about. */
  count: number;
  live: boolean;
  onLive: (on: boolean) => void;
  load: LoadReply | null;
  failure: Failure | null;
}) {
  const [width, setWidth] = useState(0);
  const machines = load?.machines ?? [];
  const some = count === 1 ? "this machine" : `the ${count} running machines on this page`;

  if (!live)
    return (
      <View
        style={{
          gap: 10,
          padding: 12,
          borderWidth: 1,
          borderColor: theme.colors.border,
          borderRadius: 8,
        }}
      >
        <SectionTitle theme={theme}>Live resources</SectionTitle>
        <Note theme={theme}>
          {`Connect over SSH to measure ${some}. This wakes sleeping machines.`}
        </Note>
        <View style={{ flexDirection: "row" }}>
          <Button
            theme={theme}
            icon="Activity"
            title="Show live stats"
            onPress={() => onLive(true)}
          />
        </View>
      </View>
    );

  const used = sum(machines, "memoryUsed");
  const memory = sum(machines, "memoryTotal");
  const diskUsed = sum(machines, "diskUsed");
  const disk = sum(machines, "diskTotal");
  const received = sum(machines, "received");
  const sent = sum(machines, "sent");
  const busiest = Math.max(0, ...machines.map((machine) => machine.cpu));
  const traffic = load?.series.network ?? [];
  const peak = Math.max(1, ...traffic.map((point) => point ?? 0));
  const share = (part: number, whole: number) =>
    `${whole ? Math.round((part / whole) * 100) : 0}%`;
  const charts = !failure && load && machines.length
    ? [
        <LoadChart
          key="cpu"
          theme={theme}
          title={count === 1 ? "CPU" : "CPU, average"}
          value={`${Math.round(sum(machines, "cpu") / machines.length)}%`}
          detail={count === 1 ? "Last 2 min" : `Busiest ${Math.round(busiest)}%`}
          points={load.series.cpu}
          limit={100}
        />,
        <LoadChart
          key="memory"
          theme={theme}
          title="Memory"
          value={share(used, memory)}
          detail={`${bytes(used)} of ${bytes(memory)}`}
          points={load.series.memory}
          limit={100}
        />,
        <LoadChart
          key="disk"
          theme={theme}
          title="Disk"
          value={share(diskUsed, disk)}
          detail={`${bytes(diskUsed)} of ${bytes(disk)}`}
          points={load.series.disk}
          limit={100}
        />,
        <LoadChart
          key="network"
          theme={theme}
          title="Network"
          value={`${bytes(received + sent)}/s`}
          detail={`↓ ${bytes(received)} ↑ ${bytes(sent)}`}
          points={traffic}
          limit={peak}
        />,
      ]
    : [];
  const columns = width >= 640 ? 4 : 2;
  const rows = [];
  for (let index = 0; index < charts.length; index += columns)
    rows.push(charts.slice(index, index + columns));
  const errors = load?.errors ?? [];
  const status = failure
    ? failure.summary
    : !machines.length && !errors.length
    ? "Connecting…"
    : count === 1
    ? errors[0]?.message ?? "Live"
    : `Live, ${machines.length} of ${count} machines on this page`;

  return (
    <View
      onLayout={(event) => setWidth(event.nativeEvent.layout.width)}
      style={{ gap: 8 }}
    >
      <SectionTitle theme={theme}>Resources · Last 2 min</SectionTitle>
      {rows.map((row, index) => (
        <View
          key={index}
          style={{ flexDirection: "row", alignItems: "stretch", gap: 8 }}
        >
          {row}
        </View>
      ))}
      <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
        <View style={{ flex: 1 }}>
          <Note theme={theme}>{status}</Note>
        </View>
        <Button theme={theme} title="Stop stats" onPress={() => onLive(false)} />
      </View>
    </View>
  );
}
