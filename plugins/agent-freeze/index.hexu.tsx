import {
  Button,
  Column,
  Divider,
  Row,
  Text,
  openPage,
  request,
  useEffect,
  useRef,
  useState,
  type HexuUi,
} from "hexu/plugin";
import type { Dashboard } from "./shared/types";

function preview(pids: number[]) {
  return pids.length
    ? "PIDs " + pids.slice(0, 8).join(", ") + (pids.length > 8 ? " +" + (pids.length - 8) : "")
    : "";
}

function FreezePage() {
  const [data, setData] = useState<Dashboard | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [confirm, setConfirm] = useState("");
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
    <Column style={{ padding: 16, gap: 10 }}>
      <Text bold>Experimental · Agent Freeze</Text>
      <Text>
        Freezing can time out connections. Session checkpoints end commands and reopen the conversation. Images can
        contain secrets.
      </Text>
      <Row style={{ gap: 8 }}>
        <Button label="Refresh" disabled={busy} onPress={() => run()} />
        {busy ? <Text muted>Working…</Text> : null}
      </Row>
      {error ? <Text>{error}</Text> : null}
      {data ? (
        <Column style={{ gap: 6 }}>
          <Text bold>
            {data.memory ?? "Unavailable"} · {data.disk}
          </Text>
          <Text>Freezer · {data.freezer}</Text>
          <Text>CRIU · {data.criu}</Text>
          <Text muted>{data.diagnostic}</Text>
          <Divider />
          <Text bold>Suspended · {data.records.length}</Text>
          {data.records.map((r) => (
            <Column key={r.agentId} style={{ gap: 5 }}>
              <Text bold>
                {r.agentId} · {r.status}
              </Text>
              <Text>
                {r.driver} · {r.engine} · {r.size} bytes
              </Text>
              <Text muted>
                {r.timestamp} · {preview(r.treePids)}
              </Text>
              {r.reason ? <Text>{r.reason}</Text> : null}
              {r.kind === "microvm-snapshot" ? (
                <Text>Restoring a stopped machine replaces its disks with the saved image.</Text>
              ) : null}
              <Row style={{ gap: 8 }}>
                {r.status === "frozen" || r.status === "checkpointed" ? (
                  <Button
                    label={r.mode === "checkpoint" ? "Resume from disk" : "Resume"}
                    disabled={busy}
                    onPress={() => run("agent_resume", { agentId: r.agentId })}
                  />
                ) : null}
                {r.status === "checkpointed" || r.status === "stale" ? (
                  <Button label="Delete" disabled={busy} onPress={() => setConfirm(r.agentId)} />
                ) : null}
              </Row>
              {confirm === r.agentId ? (
                <Row style={{ gap: 10 }}>
                  <Button label="Cancel" onPress={() => setConfirm("")} />
                  <Button
                    label="Delete permanently"
                    onPress={() => run("agent_checkpoint_delete", { agentId: r.agentId, confirm: true })}
                  />
                </Row>
              ) : null}
              <Divider />
            </Column>
          ))}
          <Text bold>Active · {data.active.length}</Text>
          {data.active.map((a) => (
            <Column key={a.agentId} style={{ gap: 5 }}>
              <Text bold>{a.title}</Text>
              <Text muted>
                {a.driver} · {preview(a.treePids)}
              </Text>
              {a.disk === "microvm-snapshot" ? (
                <Text>Stop external writes first. Disk restore can replay writes to shared folders.</Text>
              ) : null}
              <Row style={{ gap: 8 }}>
                {a.canPause !== false ? (
                  <Button
                    label={a.driver === "microvm" ? "Pause machine" : "Freeze"}
                    disabled={busy}
                    onPress={() => run("agent_freeze", { agentId: a.agentId, mode: "suspend" })}
                  />
                ) : null}
                <Button
                  label={a.disk ? "Suspend to disk · " + a.disk : "No resumable session"}
                  disabled={busy || !a.disk}
                  onPress={() => run("agent_freeze", { agentId: a.agentId, mode: "checkpoint", kind: a.disk })}
                />
              </Row>
            </Column>
          ))}
        </Column>
      ) : null}
    </Column>
  );
}
export default function contribute(ui: HexuUi) {
  ui.page({ id: "freeze", title: "Agent Freeze (Experimental)", icon: "CirclePause", Component: FreezePage });
  ui.action({
    id: "agent-freeze.open",
    title: "Agent Freeze (Experimental)",
    slash: "freeze",
    run: () => openPage("freeze"),
  });
}
