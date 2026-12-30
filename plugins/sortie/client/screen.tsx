import {
  openExternalUrl,
  useRpc,
  type PluginScreenProps,
} from "@getpaseo/plugin/client";
import { copyText, Icon } from "@getpaseo/plugin/client/ui";
import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  AccessibilityInfo,
  ActivityIndicator,
  Platform,
  Pressable,
  ScrollView,
  Text,
  TextInput,
  View,
} from "react-native";
import {
  listSessions,
  launchBackends,
  launchProfiles,
  machinesLoad,
  maxMachines,
  sortieManager,
  startTerminal,
  workspaceChoices,
  type TerminalAction,
  type WorkspaceChoice,
  readSavedLog,
  type Failure,
  type Load,
  type MachineLoad,
  type SavedLog,
  type Session,
  type Snapshot,
} from "../shared/contracts";
import { focusElement, markDisabled } from "./web";

const pageSize = 12;
const machineIcons: Record<string, string> = {
  running: "CirclePlay",
  stopped: "CircleStop",
  finished: "CircleCheck",
  refused: "TriangleAlert",
  failed: "CircleX",
};
// TurboPaseo's native client has its own ScrollView, which cannot scroll sideways, and no refs.
const inTurboPaseo =
  (ScrollView as { __primitive?: boolean }).__primitive === true;

/** Height of buttons and fields. Phones need room for a finger. */
const controlHeight = Platform.OS === "web" ? 36 : 44;

type Theme = PluginScreenProps["theme"];
type ButtonKind = "primary" | "secondary" | "danger";

function unreachable(error: unknown): Failure {
  return {
    summary: "Could not get an answer from the selected Paseo host.",
    details: error instanceof Error ? error.message : "",
  };
}

function machineLabel(state: string) {
  return state.charAt(0).toUpperCase() + state.slice(1);
}

function utc(time: string) {
  return /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}/.test(time)
    ? `${time.slice(0, 10)} ${time.slice(11, 16)} UTC`
    : time;
}

function age(time: string) {
  const minutes = Math.floor((Date.now() - Date.parse(time)) / 60_000);
  if (!(minutes >= 1)) return "just now";
  if (minutes < 60) return `${minutes} min ago`;
  if (minutes < 48 * 60) return `${Math.floor(minutes / 60)} h ago`;
  return `${Math.floor(minutes / 1440)} days ago`;
}

/** Moves keyboard or screen reader focus. TurboPaseo's native client has no refs, so it does nothing there. */
function focusOn(target: View | null | undefined) {
  if (!target) return;
  if (Platform.OS === "web") focusElement(target);
  else AccessibilityInfo.sendAccessibilityEvent(target, "focus");
}

/** iOS has no live regions. */
function useAnnouncement(message: string) {
  useEffect(() => {
    if (message && Platform.OS === "ios")
      AccessibilityInfo.announceForAccessibility(message);
  }, [message]);
}

function small(theme: Theme) {
  return theme.fontSize?.sm ?? 13;
}

function stateColor(state: string, theme: Theme) {
  if (state === "running") return theme.colors.statusSuccess;
  if (state === "failed") return theme.colors.statusDanger;
  if (state === "refused") return theme.colors.statusWarning;
  return theme.colors.foregroundMuted;
}

function Button({
  theme,
  title,
  icon,
  kind = "secondary",
  onPress,
  disabled = false,
  expanded,
  selected,
}: {
  theme: Theme;
  title: string;
  icon?: string;
  kind?: ButtonKind;
  onPress: () => void;
  disabled?: boolean;
  expanded?: boolean;
  selected?: boolean;
}) {
  const button = useRef<View>(null);
  useEffect(() => markDisabled(button.current, disabled), [disabled]);
  const { colors } = theme;
  const primary = kind === "primary";
  const ink = primary
    ? colors.accentForeground
    : kind === "danger"
    ? colors.statusDanger
    : colors.foreground;
  return (
    <Pressable
      ref={button}
      accessibilityRole="button"
      // A browser drops keyboard focus from a button that gets the `disabled` prop.
      disabled={inTurboPaseo && disabled}
      aria-disabled={disabled}
      aria-expanded={expanded}
      aria-pressed={selected}
      onPress={() => {
        if (!disabled) onPress();
      }}
      style={({ pressed }) => ({
        flexDirection: "row",
        alignItems: "center",
        justifyContent: "center",
        gap: 6,
        minHeight: controlHeight,
        paddingHorizontal: 12,
        backgroundColor: primary
          ? colors.accent
          : pressed || selected
          ? colors.surface2
          : colors.surface1,
        borderColor: primary || selected ? colors.accent : colors.border,
        borderWidth: 1,
        borderRadius: 6,
        opacity: disabled ? 0.5 : pressed && primary ? 0.85 : 1,
      })}
    >
      {icon ? <Icon name={icon} size={14} color={ink} /> : null}
      <Text style={{ color: ink, fontSize: small(theme), fontWeight: "500" }}>
        {title}
      </Text>
    </Pressable>
  );
}

function IconButton({
  theme,
  icon,
  label,
  onPress,
  disabled = false,
}: {
  theme: Theme;
  icon: string;
  label: string;
  onPress: () => void;
  disabled?: boolean;
}) {
  const button = useRef<View>(null);
  useEffect(() => markDisabled(button.current, disabled), [disabled]);
  return (
    <Pressable
      ref={button}
      accessibilityRole="button"
      accessibilityLabel={label}
      disabled={inTurboPaseo && disabled}
      aria-disabled={disabled}
      onPress={() => {
        if (!disabled) onPress();
      }}
      style={({ pressed }) => ({
        width: controlHeight,
        height: controlHeight,
        alignItems: "center",
        justifyContent: "center",
        borderRadius: 6,
        backgroundColor:
          pressed && !disabled ? theme.colors.surface2 : "transparent",
        opacity: disabled ? 0.5 : 1,
      })}
    >
      <Icon name={icon} size={16} color={theme.colors.foregroundMuted} />
    </Pressable>
  );
}

function SectionTitle({ theme, children }: { theme: Theme; children: string }) {
  return (
    <Text
      accessibilityRole="header"
      style={{
        color: theme.colors.foregroundMuted,
        fontSize: small(theme),
        fontWeight: "600",
      }}
    >
      {children}
    </Text>
  );
}

function Note({ theme, children }: { theme: Theme; children: ReactNode }) {
  return (
    <Text
      style={{ color: theme.colors.foregroundMuted, fontSize: small(theme) }}
    >
      {children}
    </Text>
  );
}

/**
 * A bordered group of rows with a line between them. The rows are not `children`, because
 * TurboPaseo's native client passes a single child without its array.
 */
function RowGroup({ theme, rows }: { theme: Theme; rows: ReactNode[] }) {
  return (
    <View
      style={{
        borderWidth: 1,
        borderColor: theme.colors.border,
        borderRadius: 8,
        overflow: "hidden",
      }}
    >
      {rows.map((row, index) => (
        <View key={index}>
          {index > 0 ? (
            <View style={{ height: 1, backgroundColor: theme.colors.border }} />
          ) : null}
          {row}
        </View>
      ))}
    </View>
  );
}

function Fact({
  theme,
  label,
  value,
  children,
}: {
  theme: Theme;
  label: string;
  value: string;
  children?: ReactNode;
}) {
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        gap: 8,
        minHeight: 34,
        paddingHorizontal: 12,
        paddingVertical: 4,
      }}
    >
      <View style={{ width: 84 }}>
        <Note theme={theme}>{label}</Note>
      </View>
      <View style={{ flex: 1 }}>
        <Text
          selectable
          style={{ color: theme.colors.foreground, fontSize: small(theme) }}
        >
          {value}
        </Text>
      </View>
      {children}
    </View>
  );
}

function EmptyState({
  theme,
  icon,
  title,
  detail,
}: {
  theme: Theme;
  icon: string;
  title: string;
  detail: string;
}) {
  return (
    <View style={{ alignItems: "center", gap: 6, paddingVertical: 32 }}>
      <Icon name={icon} size={20} color={theme.colors.foregroundMuted} />
      <Text style={{ color: theme.colors.foreground, fontWeight: "600" }}>
        {title}
      </Text>
      <Note theme={theme}>{detail}</Note>
    </View>
  );
}

function bytes(value: number) {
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

const chartHeight = 36;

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
  const slot = 100 / points.length;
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
        borderRadius: 8,
      }}
    >
      <SectionTitle theme={theme}>{title}</SectionTitle>
      <Text
        numberOfLines={1}
        style={{
          color: colors.foreground,
          fontSize: theme.fontSize?.lg ?? 17,
          fontWeight: "600",
        }}
      >
        {value}
      </Text>
      <View
        style={{
          height: chartHeight,
          borderBottomWidth: 1,
          borderBottomColor: colors.border,
        }}
      >
        {/* TurboPaseo's native client gives each flexible child of a row at least 60 px. */}
        {points.map((point, index) => (
          <View
            key={index}
            style={{
              position: "absolute",
              bottom: 0,
              left: `${index * slot}%`,
              width: `${slot * 0.7}%`,
              height:
                point === null
                  ? 0
                  : Math.max(
                      1,
                      Math.round((point / limit) * (chartHeight - 1))
                    ),
              backgroundColor: colors.accent,
            }}
          />
        ))}
      </View>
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

function readLive() {
  try {
    return localStorage.getItem(liveKey) === "on";
  } catch {
    return liveChoice;
  }
}

function writeLive(on: boolean) {
  liveChoice = on;
  try {
    localStorage.setItem(liveKey, on ? "on" : "off");
  } catch {
    // Kept in the variable.
  }
}

type LoadReply = Load & { errors: { id: string; message: string }[] };

/** Asks for the load of the machines while `live`. The server stops measuring when nobody asks. */
function useLoad(ids: string[], live: boolean) {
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

function LoadOverview({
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
        <Note theme={theme}>
          {`Live CPU, memory, disk and network of ${some}. Measuring connects over SSH and wakes sleeping machines.`}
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
  const charts = load && machines.length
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
        <Button theme={theme} title="Stop" onPress={() => onLive(false)} />
      </View>
    </View>
  );
}

function SessionRow({
  theme,
  session,
  load,
  showRepo,
  rowRef,
  onPress,
}: {
  theme: Theme;
  session: Session;
  load?: MachineLoad;
  showRepo: boolean;
  rowRef: (row: View | null) => void;
  onPress: () => void;
}) {
  const { colors } = theme;
  return (
    <Pressable
      ref={rowRef}
      accessibilityRole="button"
      accessibilityLabel={`Open ${session.name || session.id}, machine state ${
        session.machine
      }`}
      onPress={onPress}
      style={({ pressed }) => ({
        flexDirection: "row",
        alignItems: "center",
        gap: 10,
        paddingHorizontal: 12,
        paddingVertical: 8,
        backgroundColor: pressed ? colors.surface2 : "transparent",
      })}
    >
      <Icon
        name={machineIcons[session.machine] ?? "MessageCircleQuestionMark"}
        size={16}
        color={stateColor(session.machine, theme)}
      />
      <View style={{ flex: 1, gap: 2 }}>
        <Text
          numberOfLines={1}
          style={{
            color: colors.foreground,
            fontSize: theme.fontSize?.base ?? 14,
            fontWeight: "500",
          }}
        >
          {session.name || session.id}
        </Text>
        <Text
          numberOfLines={1}
          style={{ color: colors.foregroundMuted, fontSize: small(theme) }}
        >
          {[
            machineLabel(session.machine),
            session.backend,
            session.profile,
            showRepo ? session.repo : "",
          ]
            .filter(Boolean)
            .join(" · ")}
        </Text>
      </View>
      <View style={{ alignItems: "flex-end", gap: 2 }}>
        <Note theme={theme}>{age(session.created)}</Note>
        {load ? (
          <Note theme={theme}>
            {`CPU ${Math.round(load.cpu)}% · RAM ${Math.round(
              (load.memoryUsed / load.memoryTotal) * 100
            )}%`}
          </Note>
        ) : null}
      </View>
    </Pressable>
  );
}

function FailureNotice({
  failure,
  theme,
  onRetry,
}: {
  failure: Failure;
  theme: Theme;
  onRetry?: () => void;
}) {
  const [open, setOpen] = useState(false);
  const color = theme.colors.foreground;
  useAnnouncement(failure.summary);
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
      <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
        <Icon
          name="TriangleAlert"
          size={16}
          color={theme.colors.statusWarning}
        />
        <Text accessibilityRole="alert" style={{ color, flex: 1 }}>
          {failure.summary}
        </Text>
      </View>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
        {onRetry ? (
          <Button
            theme={theme}
            title="Retry"
            icon="RefreshCw"
            onPress={onRetry}
          />
        ) : null}
        {failure.details ? (
          <Button
            theme={theme}
            title={open ? "Hide details" : "Show details"}
            expanded={open}
            onPress={() => setOpen(!open)}
          />
        ) : null}
      </View>
      {open && failure.details ? (
        <Text
          selectable
          style={{
            color,
            fontFamily: "monospace",
            fontSize: theme.fontSize?.code ?? 13,
          }}
        >
          {failure.details}
        </Text>
      ) : null}
    </View>
  );
}

function SavedRunLog({ id, theme }: { id: string; theme: Theme }) {
  const readLog = useRpc(readSavedLog);
  const [log, setLog] = useState<SavedLog | null>(null);
  const [error, setError] = useState<Failure | null>(null);
  const [loading, setLoading] = useState(false);
  const [wrap, setWrap] = useState(true);
  const request = useRef(0);
  const color = theme.colors.foreground;
  const muted = theme.colors.foregroundMuted;

  useEffect(
    () => () => {
      request.current += 1;
    },
    []
  );

  async function loadLog() {
    const current = ++request.current;
    setLoading(true);
    setError(null);
    let reply: { log: SavedLog | null; error: Failure | null };
    try {
      reply = await readLog({ id });
    } catch (failure) {
      reply = { log: null, error: unreachable(failure) };
    }
    if (current !== request.current) return;
    if (reply.log) setLog(reply.log);
    setError(reply.error);
    setLoading(false);
  }

  const status = loading
    ? "Loading saved log…"
    : log
    ? `${log.lines === 1 ? "1 line" : `Last ${log.lines} lines`}, loaded ${utc(
        log.loadedAt
      )}. Not live.`
    : "";
  useAnnouncement(status);

  const text = log ? (
    <Text
      selectable
      style={{
        color,
        fontFamily: "monospace",
        fontSize: theme.fontSize?.code ?? 13,
      }}
    >
      {log.text || "The saved log is empty."}
    </Text>
  ) : null;

  return (
    <View style={{ gap: 8 }}>
      <SectionTitle theme={theme}>Saved run log</SectionTitle>
      <Note theme={theme}>
        Shows up to the last 200 saved lines. Logs may contain credentials.
      </Note>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
        <Button
          theme={theme}
          title={
            loading
              ? "Loading log…"
              : log
              ? "Reload saved log"
              : "Load saved log"
          }
          icon={log ? "RefreshCw" : "FileText"}
          onPress={loadLog}
          disabled={loading}
        />
        {log?.text && !inTurboPaseo ? (
          <Button
            theme={theme}
            title={wrap ? "Do not wrap lines" : "Wrap lines"}
            onPress={() => setWrap(!wrap)}
          />
        ) : null}
      </View>
      {status ? (
        <Text
          accessibilityLiveRegion="polite"
          style={{ color: muted, fontSize: small(theme) }}
        >
          {status}
        </Text>
      ) : null}
      {error ? (
        <FailureNotice failure={error} theme={theme} onRetry={loadLog} />
      ) : null}
      {log ? (
        <View
          style={{
            gap: 8,
            padding: 12,
            borderWidth: 1,
            borderColor: theme.colors.border,
            borderRadius: 8,
            backgroundColor: theme.colors.surface1,
          }}
        >
          {log.truncated ? (
            <Note theme={theme}>Earlier lines are not shown.</Note>
          ) : null}
          {wrap ? text : <ScrollView horizontal>{text}</ScrollView>}
        </View>
      ) : null}
    </View>
  );
}

function SessionDetails({
  session,
  overview,
  removed,
  theme,
  onTerminal,
}: {
  session: Session;
  overview: ReactNode;
  removed: boolean;
  theme: Theme;
  onTerminal: (action: TerminalAction) => void;
}) {
  const [copied, setCopied] = useState("");
  const color = theme.colors.foreground;
  useAnnouncement(copied);

  async function copyId() {
    try {
      await copyText(session.id);
      setCopied("Session ID copied.");
    } catch {
      setCopied("Could not copy. Select the ID instead.");
    }
  }

  const facts = [
    ["Backend", session.backend || "Unknown"],
    ["Profile", session.profile || "Unknown"],
    ["Repository", session.repo],
    ["Branch", session.branch],
    ["Created", utc(session.created)],
  ].filter(([, value]) => value);

  return (
    <View style={{ gap: 18 }}>
      <View style={{ gap: 8 }}>
        {removed ? (
          <Note theme={theme}>
            This session is no longer in the list. These are its last known
            details.
          </Note>
        ) : null}
        <View style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
          <Icon
            name={machineIcons[session.machine] ?? "MessageCircleQuestionMark"}
            size={16}
            color={stateColor(session.machine, theme)}
          />
          <Text style={{ color, fontWeight: "600" }}>
            {removed
              ? `Last known state: ${machineLabel(session.machine)}`
              : machineLabel(session.machine)}
          </Text>
        </View>
        {session.machineError ? (
          <Text
            selectable
            style={{ color: theme.colors.statusDanger, fontSize: small(theme) }}
          >
            {session.machineError}
          </Text>
        ) : null}
        {!removed ? (
          <SessionActions
            theme={theme}
            session={session}
            onTerminal={onTerminal}
          />
        ) : null}
      </View>
      {overview}
      <View style={{ gap: 6 }}>
        <RowGroup
          theme={theme}
          rows={[
            <Fact key="id" theme={theme} label="Session ID" value={session.id}>
              <IconButton
                theme={theme}
                icon="Copy"
                label="Copy session ID"
                onPress={copyId}
              />
            </Fact>,
            ...facts.map(([label, value]) => (
              <Fact key={label} theme={theme} label={label} value={value} />
            )),
          ]}
        />
        {copied ? (
          <Text
            accessibilityLiveRegion="polite"
            style={{
              color: theme.colors.foregroundMuted,
              fontSize: small(theme),
            }}
          >
            {copied}
          </Text>
        ) : null}
      </View>
      <SavedRunLog id={session.id} theme={theme} />
    </View>
  );
}

type SortieScreenProps = PluginScreenProps & {
  /** Only in TurboPaseo's native client: opens a page in its built-in browser. */
  openBrowser?: (url: string) => void;
};

export function SortieScreen(props: SortieScreenProps) {
  const workspaceId = props.params.workspaceId || "";
  return (
    <Sessions
      {...props}
      key={props.host.id + ":" + workspaceId}
      workspaceId={workspaceId}
    />
  );
}

function Sessions({
  host,
  layout,
  navigation,
  theme,
  workspaceId,
  openBrowser,
}: SortieScreenProps & { workspaceId: string }) {
  const list = useRpc(listSessions);
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const [workspace, setWorkspace] = useState<WorkspaceChoice | null>(null);
  const [opened, setOpened] = useState<Session | null>(null);
  const [terminalAction, setTerminalAction] = useState<TerminalAction | null>(
    null
  );
  const [query, setQuery] = useState("");
  const [page, setPage] = useState(0);
  const [error, setError] = useState<Failure | null>(null);
  const [loading, setLoading] = useState(true);
  const [, setMinute] = useState(0);
  const startManager = useRpc(sortieManager);
  const [live, setLive] = useState(readLive);
  const [openingManager, setOpeningManager] = useState(false);
  const [managerError, setManagerError] = useState<Failure | null>(null);
  const request = useRef(0);
  const refreshing = useRef(false);
  const scroller = useRef<ScrollView>(null);
  const scrollOffset = useRef(0);
  const listOffset = useRef(0);
  const heading = useRef<View>(null);
  const cards = useRef<Record<string, View | null>>({});
  const returnTo = useRef("");
  const color = theme.colors.foreground;
  const muted = theme.colors.foregroundMuted;

  async function refresh() {
    if (refreshing.current) return;
    refreshing.current = true;
    const current = ++request.current;
    setLoading(true);
    setError(null);
    let failure: Failure | null = null;
    let next: Snapshot | null = null;
    try {
      const requestInput = workspaceId ? { workspaceId } : {};
      let reply = await list({ job: 0, ...requestInput });
      while (reply.pending && current === request.current)
        reply = await list({ job: reply.job, ...requestInput });
      if (current !== request.current) return;
      if (workspaceId && reply.workspace?.id !== workspaceId) {
        failure = {
          summary: "Update Sortie on this daemon to show workspace sessions.",
          details: "",
        };
      } else {
        if (reply.workspace) setWorkspace(reply.workspace);
        next = reply.snapshot;
        failure = reply.error;
      }
    } catch (cause) {
      failure = unreachable(cause);
    }
    if (current !== request.current) return;
    refreshing.current = false;
    if (next) setSnapshot(next);
    setError(failure);
    setLoading(false);
  }

  useEffect(() => {
    void refresh();
    const clock = setInterval(() => setMinute((value) => value + 1), 60_000);
    return () => {
      clearInterval(clock);
      request.current += 1;
      refreshing.current = false;
    };
  }, []);

  const openedId = opened?.id ?? "";
  useEffect(() => {
    if (!openedId && !returnTo.current) return;
    // The page needs its new height before it can scroll.
    const timer = setTimeout(() => {
      scroller.current?.scrollTo({
        y: openedId ? 0 : listOffset.current,
        animated: false,
      });
      focusOn(openedId ? heading.current : cards.current[returnTo.current]);
    }, 0);
    return () => clearTimeout(timer);
  }, [openedId]);

  function openSession(session: Session) {
    listOffset.current = scrollOffset.current;
    returnTo.current = session.id;
    setOpened(session);
  }

  function search(value: string) {
    setQuery(value);
    setPage(0);
  }

  const needle = query.trim().toLowerCase();
  const sessions = snapshot?.sessions ?? [];
  const matching = sessions.filter((session) =>
    [
      session.name,
      session.id,
      session.machine,
      session.backend,
      session.profile,
      session.repo,
      session.branch,
    ]
      .join(" ")
      .toLowerCase()
      .includes(needle)
  );
  const running = matching.filter((session) => session.machine === "running");
  const others = matching.filter((session) => session.machine !== "running");
  const filtered = [...running, ...others];
  const pageCount = Math.max(1, Math.ceil(filtered.length / pageSize));
  const currentPage = Math.min(page, pageCount - 1);
  const visible = filtered.slice(
    currentPage * pageSize,
    (currentPage + 1) * pageSize
  );
  const groups = [
    { title: `Running (${running.length})`, isRunning: true },
    { title: `Other (${others.length})`, isRunning: false },
  ]
    .map((group) => ({
      ...group,
      rows: visible.filter(
        (session) => (session.machine === "running") === group.isRunning
      ),
    }))
    .filter((group) => group.rows.length > 0);
  const listed = sessions.find((session) => session.id === openedId);
  const shown = listed ?? opened;
  const measured = (shown ? (listed ? [listed] : []) : visible)
    .filter((session) => session.machine === "running")
    .slice(0, maxMachines)
    .map((session) => session.id);
  const { load, failure: loadFailure } = useLoad(
    measured,
    live && !terminalAction
  );
  const overview = measured.length ? (
    <LoadOverview
      theme={theme}
      count={measured.length}
      live={live}
      onLive={(on) => {
        writeLive(on);
        setLive(on);
      }}
      load={load}
      failure={loadFailure}
    />
  ) : null;

  async function openManager() {
    if (openingManager) return;
    setOpeningManager(true);
    setManagerError(null);
    try {
      let reply = await startManager({});
      while (reply.pending) reply = await startManager({});
      if (reply.error) setManagerError(reply.error);
      else if (navigation?.openBrowser && workspaceId)
        navigation.openBrowser({ url: reply.url, workspaceId });
      else if (openBrowser) openBrowser(reply.url);
      else await openExternalUrl(reply.url);
    } catch (error) {
      setManagerError(unreachable(error));
    }
    setOpeningManager(false);
  }

  const refreshStatus = loading
    ? "Refreshing sessions…"
    : error
    ? snapshot
      ? `Refresh failed. Showing data from ${utc(snapshot.updatedAt)}`
      : "Refresh failed."
    : snapshot
    ? `Updated ${utc(snapshot.updatedAt)}`
    : "";
  useAnnouncement(refreshStatus);

  const count = snapshot
    ? `${filtered.length} of ${sessions.length} sessions`
    : "";
  const [settledCount, setSettledCount] = useState("");
  useEffect(() => {
    // Typing should not queue one announcement per key.
    const timer = setTimeout(() => setSettledCount(count), 500);
    return () => clearTimeout(timer);
  }, [count]);
  useAnnouncement(settledCount);

  const freshness = loading
    ? "Refreshing…"
    : snapshot
    ? `${error ? "Stale, from" : "Updated"} ${age(snapshot.updatedAt)}`
    : "";
  const title = terminalAction
    ? terminalTitles[terminalAction]
    : shown
    ? shown.name || shown.id
    : workspaceId
    ? "Sessions"
    : "Sortie sessions";
  const position = `page ${currentPage + 1} of ${pageCount}`;

  return (
    <ScrollView
      ref={scroller}
      onScroll={(event) => {
        scrollOffset.current = event.nativeEvent.contentOffset.y;
      }}
      scrollEventThrottle={100}
      keyboardShouldPersistTaps="handled"
      style={{ flex: 1, backgroundColor: theme.colors.surface0 }}
    >
      <View
        style={{
          width: "100%",
          maxWidth: 880,
          alignSelf: "center",
          padding: layout.compact ? 16 : 24,
          gap: 18,
        }}
      >
        <View style={{ gap: 8 }}>
          <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
            {terminalAction ? (
              <IconButton
                theme={theme}
                icon="ArrowLeft"
                label="Back"
                onPress={() => setTerminalAction(null)}
              />
            ) : shown ? (
              <IconButton
                theme={theme}
                icon="ArrowLeft"
                label="Back to sessions"
                onPress={() => setOpened(null)}
              />
            ) : null}
            <View
              ref={heading}
              tabIndex={-1}
              accessible
              accessibilityRole="header"
              style={{ flex: 1, gap: 2 }}
            >
              <Text
                numberOfLines={shown ? 2 : 1}
                style={{
                  color,
                  fontSize: theme.fontSize?.lg ?? 17,
                  fontWeight: "600",
                }}
              >
                {title}
              </Text>
            </View>
            {!terminalAction && !shown ? (
              <IconButton
                theme={theme}
                icon="Globe"
                label="Open Sortie Manager"
                onPress={openManager}
                disabled={openingManager}
              />
            ) : null}
            {!terminalAction ? (
              <IconButton
                theme={theme}
                icon="RefreshCw"
                label={loading ? "Refreshing sessions" : "Refresh sessions"}
                onPress={refresh}
                disabled={loading}
              />
            ) : null}
            {!terminalAction && !shown && (!workspaceId || workspace?.git) ? (
              <Button
                theme={theme}
                kind="primary"
                icon="Plus"
                title="Launch"
                onPress={() => setTerminalAction("launch")}
              />
            ) : null}
          </View>
          <Text
            accessibilityLiveRegion="polite"
            style={{ color: muted, fontSize: small(theme) }}
          >
            {[workspace?.name || host.label, freshness]
              .filter(Boolean)
              .join(" · ")}
          </Text>
          {error ? (
            <FailureNotice failure={error} theme={theme} onRetry={refresh} />
          ) : null}
          {openingManager ? (
            <Note theme={theme}>
              Starting Sortie Manager… The first start downloads it.
            </Note>
          ) : null}
          {managerError ? (
            <FailureNotice
              failure={managerError}
              theme={theme}
              onRetry={openManager}
            />
          ) : null}
          {snapshot?.warning ? (
            <View
              style={{ flexDirection: "row", alignItems: "center", gap: 6 }}
            >
              <Icon
                name="TriangleAlert"
                size={14}
                color={theme.colors.statusWarning}
              />
              <Text
                selectable
                style={{ color, flex: 1, fontSize: small(theme) }}
              >
                {`Sortie warning: ${snapshot.warning}`}
              </Text>
            </View>
          ) : null}
        </View>

        {terminalAction ? (
          <TerminalForm
            key={terminalAction}
            action={terminalAction}
            session={shown}
            fixedWorkspace={workspace}
            theme={theme}
            navigation={navigation}
          />
        ) : shown ? (
          <SessionDetails
            key={shown.id}
            session={shown}
            overview={overview}
            removed={!listed}
            theme={theme}
            onTerminal={setTerminalAction}
          />
        ) : snapshot ? (
          <View style={{ gap: 12 }}>
            {overview}
            {sessions.length > 0 ? (
              <View
                style={{
                  flexDirection: "row",
                  alignItems: "center",
                  gap: 8,
                  minHeight: controlHeight,
                  paddingHorizontal: 10,
                  backgroundColor: theme.colors.surface1,
                  borderColor: theme.colors.border,
                  borderWidth: 1,
                  borderRadius: 6,
                }}
              >
                <Icon name="Search" size={14} color={muted} />
                <TextInput
                  accessibilityLabel="Search sessions by name, ID, state, backend, profile, repository or branch"
                  placeholder="Search sessions"
                  placeholderTextColor={muted}
                  value={query}
                  onChangeText={search}
                  autoCapitalize="none"
                  autoCorrect={false}
                  style={{
                    flex: 1,
                    color,
                    fontSize: small(theme),
                    minHeight: controlHeight - 2,
                  }}
                />
                {query ? (
                  <IconButton
                    theme={theme}
                    icon="X"
                    label="Clear search"
                    onPress={() => search("")}
                  />
                ) : null}
              </View>
            ) : (
              <EmptyState
                theme={theme}
                icon="Server"
                title="No Sortie sessions"
                detail={
                  workspaceId
                    ? "None run on this workspace’s branch."
                    : "None run on this host."
                }
              />
            )}
            {needle && settledCount && filtered.length > 0 ? (
              <Text
                accessibilityLiveRegion="polite"
                style={{ color: muted, fontSize: small(theme) }}
              >
                {settledCount}
              </Text>
            ) : null}
            {sessions.length > 0 && filtered.length === 0 ? (
              <EmptyState
                theme={theme}
                icon="Search"
                title="No matches"
                detail="No sessions match your search."
              />
            ) : null}
            {groups.map((group) => (
              <View key={group.title} style={{ gap: 6 }}>
                <SectionTitle theme={theme}>{group.title}</SectionTitle>
                <RowGroup
                  theme={theme}
                  rows={group.rows.map((session) => (
                    <SessionRow
                      key={session.id}
                      theme={theme}
                      session={session}
                      load={load?.machines.find(
                        (machine) => machine.id === session.id
                      )}
                      showRepo={!workspaceId}
                      rowRef={(row) => {
                        cards.current[session.id] = row;
                      }}
                      onPress={() => openSession(session)}
                    />
                  ))}
                />
              </View>
            ))}
            {pageCount > 1 ? (
              <View
                style={{
                  flexDirection: "row",
                  alignItems: "center",
                  justifyContent: "center",
                  gap: 8,
                }}
              >
                <IconButton
                  theme={theme}
                  icon="ChevronLeft"
                  label={`Previous page, ${position}`}
                  onPress={() => setPage(currentPage - 1)}
                  disabled={currentPage === 0}
                />
                <Note theme={theme}>
                  {`Page ${currentPage + 1} of ${pageCount}`}
                </Note>
                <IconButton
                  theme={theme}
                  icon="ChevronRight"
                  label={`Next page, ${position}`}
                  onPress={() => setPage(currentPage + 1)}
                  disabled={currentPage + 1 === pageCount}
                />
              </View>
            ) : null}
          </View>
        ) : loading ? (
          <View style={{ alignItems: "center", paddingVertical: 32 }}>
            <ActivityIndicator color={muted} />
          </View>
        ) : null}
      </View>
    </ScrollView>
  );
}

const terminalTitles: Record<TerminalAction, string> = {
  attach: "Open terminal",
  follow: "Follow logs",
  launch: "Launch session",
  stop: "Stop workload",
  resume: "Resume machine",
  release: "Release machine",
};

function SessionActions({
  theme,
  session,
  onTerminal,
}: {
  theme: Theme;
  session: Session;
  onTerminal: (action: TerminalAction) => void;
}) {
  return (
    <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
      <Button
        theme={theme}
        kind="primary"
        icon="SquareTerminal"
        title={terminalTitles.attach}
        onPress={() => onTerminal("attach")}
      />
      <Button
        theme={theme}
        icon="FileText"
        title={terminalTitles.follow}
        onPress={() => onTerminal("follow")}
      />
      {session.machine === "running" ? (
        <Button
          theme={theme}
          icon="CircleStop"
          title={terminalTitles.stop}
          onPress={() => onTerminal("stop")}
        />
      ) : null}
      {session.machine !== "running" &&
      ["grok", "runpod"].includes(session.backend) ? (
        <Button
          theme={theme}
          icon="CirclePlay"
          title={terminalTitles.resume}
          onPress={() => onTerminal("resume")}
        />
      ) : null}
      <Button
        theme={theme}
        kind="danger"
        icon="Trash2"
        title={terminalTitles.release}
        onPress={() => onTerminal("release")}
      />
    </View>
  );
}

const explanations: Partial<Record<TerminalAction, string>> = {
  follow:
    "Close the terminal to stop following the log. The workload keeps running.",
  stop: "This stops the workload and preserves its machine and files.",
  release:
    "Release removes the machine and may permanently delete its cloud conversation and files. Sortie’s safety checks still apply.",
};

function Choices({
  theme,
  title,
  options,
  value,
  onChange,
}: {
  theme: Theme;
  title: string;
  options: readonly string[];
  value: string;
  onChange: (value: string) => void;
}) {
  return (
    <View style={{ gap: 8 }}>
      <SectionTitle theme={theme}>{title}</SectionTitle>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
        {options.map((option) => (
          <Button
            key={option}
            theme={theme}
            title={option}
            icon={option === value ? "Check" : undefined}
            selected={option === value}
            onPress={() => onChange(option)}
          />
        ))}
      </View>
    </View>
  );
}

function TerminalForm({
  action,
  session,
  fixedWorkspace,
  theme,
  navigation,
}: {
  action: TerminalAction;
  session: Session | null;
  fixedWorkspace: WorkspaceChoice | null;
  theme: Theme;
  navigation: PluginScreenProps["navigation"];
}) {
  const browse = useRpc(workspaceChoices);
  const profilesRpc = useRpc(launchProfiles);
  const start = useRpc(startTerminal);
  const [query, setQuery] = useState("");
  const [choices, setChoices] = useState<WorkspaceChoice[]>([]);
  const [more, setMore] = useState(false);
  const [pickedWorkspace, setWorkspace] = useState<WorkspaceChoice | null>(
    null
  );
  const workspace = fixedWorkspace ?? pickedWorkspace;
  const [profiles, setProfiles] = useState<string[]>([]);
  const [profile, setProfile] = useState("");
  const [backend, setBackend] = useState("");
  const [confirmation, setConfirmation] = useState("");
  const [failure, setFailure] = useState<Failure | null>(null);
  const [loading, setLoading] = useState(true);
  const [starting, setStarting] = useState(false);
  const [started, setStarted] = useState("");
  const searching = useRef(false);
  const submitting = useRef(false);
  const color = theme.colors.foreground;
  const muted = theme.colors.foregroundMuted;
  const launching = action === "launch";
  const sessionName = session?.name || session?.id || "";
  const inputStyle = {
    color,
    fontSize: small(theme),
    minHeight: controlHeight,
    paddingHorizontal: 10,
    borderColor: theme.colors.border,
    borderWidth: 1,
    borderRadius: 6,
    backgroundColor: theme.colors.surface1,
  };

  async function findWorkspaces() {
    if (searching.current) return;
    searching.current = true;
    setLoading(true);
    setFailure(null);
    try {
      const reply = await browse({ query });
      setChoices(reply.workspaces);
      setMore(reply.more);
    } catch (error) {
      setFailure(unreachable(error));
    } finally {
      searching.current = false;
      setLoading(false);
    }
  }

  async function getProfiles() {
    try {
      const reply = await profilesRpc({});
      setProfiles(reply.profiles);
      if (reply.error) setFailure(reply.error);
    } catch (error) {
      setFailure(unreachable(error));
    }
  }

  useEffect(() => {
    if (!fixedWorkspace) void findWorkspaces();
    if (launching) void getProfiles();
  }, []);

  const enabled =
    !!workspace &&
    !starting &&
    !started &&
    (launching ? workspace.git && !!profile && !!backend : !!session) &&
    (action !== "release" || confirmation === sessionName);

  async function submit() {
    if (!workspace || !enabled || submitting.current) return;
    submitting.current = true;
    setStarting(true);
    setFailure(null);
    try {
      const reply = await start({
        workspaceId: workspace.id,
        action,
        sessionId: session?.id ?? "",
        profile,
        backend,
        confirmation,
      });
      if (reply.error) setFailure(reply.error);
      else setStarted(reply.title);
    } catch (error) {
      setFailure(unreachable(error));
    } finally {
      submitting.current = false;
      setStarting(false);
    }
  }

  return (
    <View style={{ gap: 12 }}>
      {started && workspace ? (
        <View style={{ gap: 8 }}>
          <Text accessibilityLiveRegion="polite" style={{ color }}>
            {`Created “${started}” in ${workspace.name}. Open its terminal to see the output.`}
          </Text>
          {navigation?.openWorkspace ? (
            <View style={{ alignItems: "flex-start" }}>
              <Button
                theme={theme}
                title="Open workspace"
                onPress={() =>
                  navigation.openWorkspace({ workspaceId: workspace.id })
                }
              />
            </View>
          ) : null}
        </View>
      ) : (
        <View style={{ gap: 18 }}>
          {sessionName || explanations[action] ? (
            <View style={{ gap: 4 }}>
              {sessionName ? (
                <Text style={{ color, fontWeight: "600" }}>{sessionName}</Text>
              ) : null}
              {explanations[action] ? (
                <Note theme={theme}>{explanations[action]}</Note>
              ) : null}
            </View>
          ) : null}
          <View style={{ gap: 8 }}>
            <SectionTitle theme={theme}>
              {workspace ? "Workspace" : "Choose a workspace"}
            </SectionTitle>
            {workspace ? (
              <RowGroup
                theme={theme}
                rows={[
                  <Fact
                    key="name"
                    theme={theme}
                    label="Name"
                    value={workspace.name}
                  >
                    {!fixedWorkspace ? (
                      <IconButton
                        theme={theme}
                        icon="Pencil"
                        label="Change workspace"
                        onPress={() => setWorkspace(null)}
                      />
                    ) : null}
                  </Fact>,
                  ...(launching
                    ? [
                        <Fact
                          key="repository"
                          theme={theme}
                          label="Repository"
                          value={workspace.project || workspace.name}
                        />,
                        <Fact
                          key="branch"
                          theme={theme}
                          label="Branch"
                          value={workspace.branch || "current checkout"}
                        />,
                      ]
                    : []),
                ]}
              />
            ) : (
              <View style={{ gap: 8 }}>
                <TextInput
                  accessibilityLabel="Find a workspace"
                  placeholder="Search by workspace name"
                  placeholderTextColor={muted}
                  value={query}
                  onChangeText={setQuery}
                  onSubmitEditing={findWorkspaces}
                  style={inputStyle}
                />
                <View style={{ flexDirection: "row" }}>
                  <Button
                    theme={theme}
                    icon="Search"
                    title={
                      loading ? "Loading workspaces…" : "Search workspaces"
                    }
                    onPress={findWorkspaces}
                    disabled={loading}
                  />
                </View>
                {!loading && !choices.length ? (
                  <Note theme={theme}>
                    No matching workspaces. Select a host with an active
                    workspace or change the search.
                  </Note>
                ) : null}
                <View
                  style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}
                >
                  {choices.map((choice) => (
                    <Button
                      key={choice.id}
                      theme={theme}
                      icon="Folder"
                      title={choice.name}
                      onPress={() => setWorkspace(choice)}
                      disabled={launching && !choice.git}
                    />
                  ))}
                </View>
                {more ? (
                  <Note theme={theme}>
                    Refine the search to find more workspaces.
                  </Note>
                ) : null}
              </View>
            )}
          </View>
          {launching && workspace ? (
            <Choices
              theme={theme}
              title="Backend"
              options={launchBackends}
              value={backend}
              onChange={setBackend}
            />
          ) : null}
          {launching && workspace ? (
            <View style={{ gap: 8 }}>
              <Choices
                theme={theme}
                title="Profile"
                options={profiles}
                value={profile}
                onChange={setProfile}
              />
              {!profiles.length ? (
                <View style={{ flexDirection: "row" }}>
                  <Button
                    theme={theme}
                    icon="RefreshCw"
                    title="Reload profiles"
                    onPress={getProfiles}
                  />
                </View>
              ) : null}
            </View>
          ) : null}
          {action === "release" ? (
            <View style={{ gap: 8 }}>
              <Note theme={theme}>{`Type ${sessionName} to confirm.`}</Note>
              <TextInput
                accessibilityLabel={`Type ${sessionName} to confirm release`}
                placeholder={sessionName}
                placeholderTextColor={muted}
                value={confirmation}
                onChangeText={setConfirmation}
                autoCapitalize="none"
                autoCorrect={false}
                style={inputStyle}
              />
            </View>
          ) : null}
          <View style={{ gap: 8 }}>
            {launching && workspace ? (
              <Note theme={theme}>
                The selected backend may charge for the machine. Sortie does not
                provide a cost estimate for this launch.
              </Note>
            ) : null}
            <View style={{ flexDirection: "row" }}>
              <Button
                theme={theme}
                kind={action === "release" ? "danger" : "primary"}
                title={starting ? "Starting terminal…" : terminalTitles[action]}
                onPress={submit}
                disabled={!enabled}
              />
            </View>
          </View>
        </View>
      )}
      {failure ? <FailureNotice failure={failure} theme={theme} /> : null}
    </View>
  );
}
