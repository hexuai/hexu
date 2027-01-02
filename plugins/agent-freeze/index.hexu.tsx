import { useAgent } from "@getpaseo/plugin/client";
import { Pressable, useWindowDimensions } from "react-native";
import {
  Button,
  Column,
  Divider,
  Icon,
  Row,
  Text,
  openPage,
  request,
  useEffect,
  useRef,
  useState,
  useTheme,
  type HexuUi,
  type Node,
} from "hexu/plugin";
import type { Dashboard, Driver, Entry, Kind } from "./shared/types";

const drivers: Record<Driver, string> = {
  "linux-cgroup": "Linux cgroups",
  "linux-criu": "Linux CRIU",
  "windows-win32": "Windows",
  "macos-posix": "macOS",
  microvm: "Virtual machine",
  "wsl2-criu": "WSL2 CRIU",
};

const checkpoints: Record<Kind, string> = {
  memory: "In memory",
  "criu-image": "CRIU image",
  "durable-session": "Provider session",
  "microvm-durable-session": "VM session",
  "microvm-guest-criu": "Guest CRIU image",
  "microvm-snapshot": "VM snapshot",
};

const split = { justifyContent: "space-between", flexWrap: "wrap", gap: 12, rowGap: 8 };
const actions = { gap: 8, flexWrap: "wrap" };
const caption = { fontSize: 13 };
const statuses: Record<Entry["status"], string> = {
  frozen: "Frozen",
  checkpointed: "Saved",
  preparing: "Preparing",
  restoring: "Restoring",
  stale: "Stale",
};

type Colors = ReturnType<typeof useTheme>["colors"];

function tones(colors: Colors) {
  const dark = parseInt(colors.surface0.slice(3, 5), 16) < 128;
  return {
    ice: dark ? "#7dd3fc" : "#0369a1",
    disk: dark ? "#c4b5fd" : "#6d42be",
    tint: dark ? "22" : "16",
  };
}

function Action({
  icon,
  label,
  tone,
  disabled,
  onPress,
}: {
  icon: string;
  label: string;
  tone?: string;
  disabled?: boolean;
  onPress: () => unknown;
}) {
  const { colors } = useTheme();
  const ink = tone || colors.foreground;
  return (
    <Pressable
      onPress={onPress}
      disabled={disabled}
      accessibilityLabel={label}
      style={
        tone
          ? { backgroundColor: tone + tones(colors).tint, borderRadius: 8, paddingHorizontal: 10, gap: 6 }
          : undefined
      }
    >
      <Icon name={icon} color={ink} size={16} />
      <Text style={{ color: ink, fontWeight: "500" }}>{label}</Text>
    </Pressable>
  );
}

function Portrait({ id }: { id: string }) {
  const { colors } = useTheme();
  const { ice, disk, tint } = tones(colors);
  const inks = [ice, disk, colors.statusSuccess, colors.statusWarning, colors.statusDanger];
  let seed = 0;
  for (let i = 0; i < id.length; i++) seed = (seed * 31 + id.charCodeAt(i)) >>> 0;
  const ink = inks[seed % inks.length];
  const pixel = (x: number, y: number, width: number, height: number, color = ink) => (
    <Column
      style={{
        position: "absolute",
        left: 5 + 3 * x,
        top: 5 + 3 * y,
        width: width * 3,
        height: height * 3,
        backgroundColor: color,
      }}
    />
  );
  const ears = seed % 3;
  const eyes = 1 + (seed % 2);
  return (
    <Column style={{ width: 34, height: 34, borderRadius: 10, backgroundColor: ink + tint }}>
      {pixel(1, 3, 6, 3)}
      {pixel(2, 2, 4, 5)}
      {pixel(0, 3 + (seed % 2), 1, 2)}
      {pixel(7, 3 + (seed % 2), 1, 2)}
      {pixel(1 + ears, 1, 1, 2)}
      {pixel(6 - ears, 1, 1, 2)}
      {pixel(2, 4, 1, eyes, colors.surface0)}
      {pixel(5, 4, 1, eyes, colors.surface0)}
    </Column>
  );
}

function AgentList({ title, count, children }: { title: string; count: number; children: Node }) {
  const { colors } = useTheme();
  return (
    <Column style={{ gap: 10 }}>
      <Row>
        <Text bold style={{ fontSize: 17 }}>
          {title}
        </Text>
        <Column
          style={{ paddingHorizontal: 7, paddingVertical: 2, backgroundColor: colors.surface2, borderRadius: 10 }}
        >
          <Text bold muted style={caption}>
            {count}
          </Text>
        </Column>
      </Row>
      <Column style={{ gap: 0, borderColor: colors.border, borderWidth: 1, borderRadius: 14, paddingHorizontal: 16 }}>
        {children}
      </Column>
    </Column>
  );
}

function AgentRow({
  id,
  first,
  title,
  summary,
  controls,
  children,
}: {
  id: string;
  first: boolean;
  title?: string;
  summary: string;
  controls: Node;
  children?: Node;
}) {
  const compact = useWindowDimensions().width < 580;
  const agent = useAgent(id);
  const identity = (
    <Row style={{ gap: 12, flex: compact ? 0 : 1 }}>
      <Portrait id={id} />
      <Column style={{ gap: 4, flex: 1 }}>
        <Text bold style={{ fontSize: 15 }}>
          {title || (agent?.id === id && agent.title) || id}
        </Text>
        <Text muted style={caption}>
          {summary}
        </Text>
      </Column>
    </Row>
  );
  const buttons = <Row style={{ flexWrap: "wrap", gap: 6 }}>{controls}</Row>;
  return (
    <Column style={{ gap: 0 }}>
      {first ? null : <Divider />}
      <Column style={{ gap: 10, paddingVertical: 13 }}>
        {compact ? (
          [identity, buttons]
        ) : (
          <Row style={{ gap: 12 }}>
            {identity}
            {buttons}
          </Row>
        )}
        {children}
      </Column>
    </Column>
  );
}

function Modes() {
  const { colors } = useTheme();
  const { ice, disk, tint } = tones(colors);
  const compact = useWindowDimensions().width < 680;
  const option = (icon: string, color: string, title: string, note: string) => (
    <Row style={{ gap: 12, flex: compact ? 0 : 1, padding: 16, backgroundColor: color + tint, borderRadius: 12 }}>
      <Icon name={icon} size={22} color={color} />
      <Column style={{ gap: 4, flex: 1 }}>
        <Text bold style={{ color, fontSize: 15 }}>
          {title}
        </Text>
        <Text muted style={caption}>
          {note}
        </Text>
      </Column>
    </Row>
  );
  const choices = [
    option("Snowflake", ice, "Freeze in memory", "Keep processes in RAM. Connections may time out."),
    option("HardDrive", disk, "Suspend to disk", "Saving a session stops commands. Images may hold secrets."),
  ];
  return compact ? <Column>{choices}</Column> : <Row style={{ alignItems: "stretch", gap: 12 }}>{choices}</Row>;
}

function processes(pids: number[]) {
  return pids.length + (pids.length === 1 ? " process" : " processes");
}

function FreezePage() {
  const { colors } = useTheme();
  const { ice, disk } = tones(colors);
  const [data, setData] = useState<Dashboard | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [confirm, setConfirm] = useState("");
  const [details, setDetails] = useState(false);
  const pending = useRef(false);
  async function run(method?: string, args?: object) {
    if (pending.current) return;
    pending.current = true;
    setBusy(true);
    setError("");
    setConfirm("");
    try {
      if (method) await request(method, args ?? {});
      setData(await request<Dashboard>("agent_freeze.dashboard", {}));
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      pending.current = false;
      setBusy(false);
    }
  }
  useEffect(() => {
    void run();
  }, []);

  return (
    <Column style={{ gap: 20 }}>
      <Row style={split}>
        <Column style={{ gap: 6 }}>
          <Row style={actions}>
            <Text bold style={{ fontSize: 24 }}>
              Agent Freeze
            </Text>
            <Column
              style={{ paddingHorizontal: 8, paddingVertical: 3, backgroundColor: colors.surface2, borderRadius: 6 }}
            >
              <Text muted style={{ fontSize: 12, fontWeight: "500" }}>
                Experimental
              </Text>
            </Column>
          </Row>
          {data ? (
            <Row style={{ gap: 6 }}>
              <Icon
                name={data.memory ? "CircleCheck" : "TriangleAlert"}
                size={14}
                color={data.memory ? colors.statusSuccess : colors.statusWarning}
              />
              <Text muted>{data.memory ? "Host ready · " + drivers[data.memory] : "Host unavailable"}</Text>
            </Row>
          ) : null}
        </Column>
        <Row style={actions}>
          {data ? (
            <Action
              icon="SlidersHorizontal"
              label={details ? "Hide details" : "Show details"}
              onPress={() => setDetails(!details)}
            />
          ) : null}
          <Action icon="RefreshCw" label={busy ? "Working…" : "Refresh"} disabled={busy} onPress={() => run()} />
        </Row>
      </Row>
      {error ? <Text style={{ color: colors.statusDanger }}>{error}</Text> : null}
      {data ? (
        <Column style={{ gap: 22 }}>
          {details || !data.memory ? (
            <Column style={{ gap: 6, padding: 14, backgroundColor: colors.surface2, borderRadius: 10 }}>
              {data.memory ? (
                <Text bold>
                  Disk checkpoint · {data.disk === "process-image" ? "Process image" : "Provider session"}
                </Text>
              ) : null}
              <Text muted>Freezer · {data.freezer}</Text>
              <Text muted>CRIU · {data.criu}</Text>
              <Text muted>{data.diagnostic}</Text>
            </Column>
          ) : null}
          <Modes />
          {data.records.length ? (
            <AgentList title="Suspended agents" count={data.records.length}>
              {data.records.map((r, index) => (
                <AgentRow
                  key={r.agentId}
                  id={r.agentId}
                  first={index === 0}
                  summary={[
                    statuses[r.status],
                    checkpoints[r.kind],
                    r.timestamp.slice(0, 16).replace("T", " ") + " UTC",
                  ].join(" · ")}
                  controls={[
                    r.status === "frozen" || r.status === "checkpointed" ? (
                      <Action
                        icon="CirclePlay"
                        tone={colors.statusSuccess}
                        label={r.mode === "checkpoint" ? "Resume from disk" : "Resume"}
                        disabled={busy}
                        onPress={() => run("agent_resume", { agentId: r.agentId })}
                      />
                    ) : null,
                    r.status === "checkpointed" || r.status === "stale" ? (
                      <Action
                        icon="Trash"
                        label="Delete"
                        disabled={busy || confirm === r.agentId}
                        onPress={() => setConfirm(r.agentId)}
                      />
                    ) : null,
                  ]}
                >
                  {confirm === r.agentId ? (
                    <Row style={actions}>
                      <Text>Delete this saved checkpoint?</Text>
                      <Button label="Cancel" onPress={() => setConfirm("")} />
                      <Button
                        label="Delete permanently"
                        onPress={() => run("agent_checkpoint_delete", { agentId: r.agentId, confirm: true })}
                      />
                    </Row>
                  ) : null}
                  {r.reason ? <Text>{r.reason}</Text> : null}
                  {r.kind === "microvm-snapshot" ? (
                    <Text>Restoring a stopped machine replaces its disks with the saved image.</Text>
                  ) : null}
                  {details ? (
                    <Text muted style={caption}>
                      {r.agentId} · {r.driver} · {r.engine} · {r.size} bytes · {r.timestamp}
                      {r.treePids.length ? " · PIDs " + r.treePids.join(", ") : ""}
                    </Text>
                  ) : null}
                </AgentRow>
              ))}
            </AgentList>
          ) : null}
          <AgentList title="Active agents" count={data.active.length}>
            {data.active.length === 0 ? (
              <Column style={{ paddingVertical: 20 }}>
                <Text muted>
                  {data.memory
                    ? "No active agents eligible for freezing."
                    : "Agent discovery is unavailable until the host is ready."}
                </Text>
              </Column>
            ) : null}
            {data.active.map((a, index) => (
              <AgentRow
                key={a.agentId}
                id={a.agentId}
                first={index === 0}
                title={a.title}
                summary={
                  (a.treePids.length ? processes(a.treePids) : drivers[a.driver]) +
                  " · " +
                  (a.disk ? checkpoints[a.disk] : "No resumable session")
                }
                controls={[
                  a.canPause !== false ? (
                    <Action
                      icon="Snowflake"
                      tone={ice}
                      label={a.driver === "microvm" ? "Pause machine" : "Freeze"}
                      disabled={busy}
                      onPress={() => run("agent_freeze", { agentId: a.agentId, mode: "suspend" })}
                    />
                  ) : null,
                  <Action
                    icon="HardDrive"
                    tone={a.disk ? disk : colors.foregroundMuted}
                    label="Suspend to disk"
                    disabled={busy || !a.disk}
                    onPress={() => run("agent_freeze", { agentId: a.agentId, mode: "checkpoint", kind: a.disk })}
                  />,
                ]}
              >
                {a.disk === "microvm-snapshot" ? (
                  <Text>Stop external writes first. Disk restore can replay writes to shared folders.</Text>
                ) : null}
                {details ? (
                  <Text muted style={caption}>
                    {a.driver}
                    {a.treePids.length ? " · PIDs " + a.treePids.join(", ") : ""}
                  </Text>
                ) : null}
              </AgentRow>
            ))}
          </AgentList>
        </Column>
      ) : busy ? (
        <Text muted>Checking host capabilities…</Text>
      ) : null}
    </Column>
  );
}
export default function contribute(ui: HexuUi) {
  ui.page({ id: "freeze", title: "Agent Freeze (Experimental)", icon: "Snowflake", Component: FreezePage });
  ui.action({
    id: "agent-freeze.open",
    title: "Agent Freeze (Experimental)",
    slash: "freeze",
    run: () => openPage("freeze"),
  });
}
