import {
  Button, Chip, Column, Divider, Row, Text, request, useEffect, useRef, useState, useTheme, type HexuUi,
} from "hexu/plugin";

type State = "running" | "passed" | "failed";
type Filter = State | "all";
interface Build { id: string; name: string; state: State; log: string[] }
interface Feed { builds: Build[] }

const filters: { name: string; value: Filter }[] = [
  { name: "All", value: "all" },
  { name: "Running", value: "running" },
  { name: "Passed", value: "passed" },
  { name: "Failed", value: "failed" },
];

function Dashboard() {
  const { colors } = useTheme();
  const [builds, setBuilds] = useState<Build[] | null>(null);
  const [filter, setFilter] = useState<Filter>("all");
  const [expanded, setExpanded] = useState("");
  const [error, setError] = useState("");
  const [changing, setChanging] = useState(false);
  const inFlight = useRef(false);

  const run = (method: string, input = {}) => {
    if (inFlight.current) return;
    inFlight.current = true;
    if (method !== "builds.status") setChanging(true);
    return request<Feed>(method, input).then(
      (feed) => { setBuilds(feed.builds); setError(""); },
      (failure: Error) => setError(failure.message),
    ).finally(() => {
      inFlight.current = false;
      setChanging(false);
    });
  };
  useEffect(() => {
    void run("builds.refresh");
    const interval = setInterval(() => run("builds.status"), 3000);
    return () => clearInterval(interval);
  }, []);

  const visible = builds?.filter((build) => filter === "all" || build.state === filter);
  return (
    <Column style={{ padding: 16, gap: 12 }}>
      <Row>
        <Text bold>Build monitor</Text>
        <Button label="Refresh" disabled={changing} onPress={() => run("builds.refresh")} />
      </Row>
      <Text muted>Demo feed · polls every 3 seconds</Text>
      <Row>
        {filters.map((choice) => <Chip key={choice.value}
          label={choice.value === filter ? choice.name + " ✓" : choice.name} onPress={() => setFilter(choice.value)} />)}
      </Row>
      {error ? <Text style={{ color: colors.statusDanger }}>{error}</Text> : null}
      {!builds && !error ? <Text muted>Loading builds</Text> : null}
      {visible && visible.length === 0 ? <Text muted>No builds match this filter.</Text> : null}
      {visible?.map((build) => (
        <Column key={build.id} style={{ backgroundColor: colors.surface1, padding: 12, borderRadius: 6 }}>
          <Row>
            <Text bold>{build.name}</Text>
            <Text style={{ color: build.state === "failed" ? colors.statusDanger
              : build.state === "passed" ? colors.statusSuccess : colors.statusWarning }}>{build.state}</Text>
          </Row>
          <Row>
            <Button label={expanded === build.id ? "Hide log" : "Show log"}
              onPress={() => setExpanded(expanded === build.id ? "" : build.id)} />
            {build.state === "failed" ? <Button label="Retry build" disabled={changing}
              onPress={() => run("builds.retry", { id: build.id })} /> : null}
          </Row>
          {expanded === build.id ? <Column>
            <Divider />
            {build.log.map((line) => <Text key={line} muted>{line}</Text>)}
          </Column> : null}
        </Column>
      ))}
    </Column>
  );
}

export default function contribute(ui: HexuUi) {
  ui.page({ id: "builds", title: "Build Monitor", icon: "Activity", Component: Dashboard });
  ui.action({ id: "builds.status", title: "Read build status", effect: "read", run: () => request("builds.status") });
  ui.action({
    id: "builds.retry", title: "Retry a failed build", effect: "change",
    input: { type: "object", properties: { id: { type: "string", minLength: 1, maxLength: 32 } }, required: ["id"] },
    run: (input) => request("builds.retry", input),
  });
}
