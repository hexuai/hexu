import { Button, Column, Text, request, useEffect, useState, useTheme, type HexuUi } from "hexu/plugin";

interface Status { available: boolean; version: string | null }

function ToolCard() {
  const { colors } = useTheme();
  const [status, setStatus] = useState<Status | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const load = (method: string) => {
    setBusy(true);
    setError("");
    return request<Status>(method).then(setStatus, (failure: Error) => setError(failure.message))
      .finally(() => setBusy(false));
  };
  useEffect(() => { void load("tool.status"); }, []);
  return <Column style={{ padding: 16 }}>
    <Column style={{ padding: 12, borderRadius: 6, backgroundColor: colors.surface1 }}>
      <Text bold>Git on this daemon</Text>
      <Text>{status === null ? error || "Checking availability" : status.available
        ? "Available · version " + status.version : "Git is unavailable on the daemon PATH."}</Text>
      {status && error ? <Text style={{ color: colors.statusDanger }}>{error}</Text> : null}
      <Button label="Check again" disabled={busy} onPress={() => load("tool.refresh")} />
    </Column>
  </Column>;
}

export default function contribute(ui: HexuUi) {
  ui.page({ id: "tool", title: "Tool Status", icon: "Wrench", Component: ToolCard });
  ui.action({ id: "tool.status", title: "Read Git version and availability", effect: "read", run: () => request("tool.status") });
  ui.action({ id: "tool.refresh", title: "Recheck Git availability", effect: "read", run: () => request("tool.refresh") });
}
