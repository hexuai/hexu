import {
  Button, Column, Divider, Row, Switch, Text, TextField, openPage, openUrl,
  request, useEffect, useRef, useState, type HexuUi, type PlaceProps,
} from "hexu/plugin";
import type { Change, DiffLine, Provider, State, Verdict } from "./shared/types";

interface Project { provider: Provider; project: string }
interface InboxResult { changes: Change[]; more: boolean }
interface ReviewState { viewed: string[]; session: string | null }
interface Files extends ReviewState { revision: string; open: boolean; paths: string[]; more: boolean }
interface Diff { lines: DiffLine[]; more: boolean }

function useOperation() {
  const active = useRef(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  async function run(action: () => Promise<void>) {
    if (active.current) return;
    active.current = true;
    setBusy(true);
    setError("");
    try {
      await action();
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      active.current = false;
      setBusy(false);
    }
  }
  return { busy, error, run };
}

function FileDiff({ input, open }: {
  input: Project & { number: number; revision: string; page: number; path: string };
  open: boolean;
}) {
  const { busy, error, run } = useOperation();
  const [offset, setOffset] = useState(0);
  const [diff, setDiff] = useState<Diff | null>(null);
  const [anchor, setAnchor] = useState<DiffLine | null>(null);
  const [body, setBody] = useState("");
  const [posted, setPosted] = useState(false);
  const load = (next: number) => run(async () => {
    setDiff(await request<Diff>("forge.diff", { ...input, offset: next }));
    setOffset(next);
  });
  useEffect(() => { void load(0); }, []);
  return <Column style={{ gap: 4 }}>
    <Text bold>{input.path}</Text>
    {error ? <Text>{error}</Text> : null}
    {!diff && !busy ? <Button label="Retry diff" onPress={() => load(0)} /> : null}
    {diff && !diff.lines.length ? <Text muted>Forge did not provide a text diff.</Text> : null}
    {diff?.lines.map((line) => <Row key={line.index} style={{ gap: 8 }}>
      {open && (line.old !== null || line.new !== null)
        ? <Button label={(line.old ?? "") + " | " + (line.new ?? "")} disabled={busy}
            onPress={() => { setAnchor(line); setPosted(false); }} />
        : null}
      <Text>{line.text || " "}</Text>
    </Row>)}
    <Row style={{ gap: 8 }}>
      <Button label="Previous lines" disabled={busy || offset === 0} onPress={() => load(offset - 80)} />
      <Button label="Next lines" disabled={busy || !diff?.more} onPress={() => load(offset + 80)} />
    </Row>
    {anchor ? <Column style={{ gap: 6 }}>
      <Text>Comment on {anchor.new === null ? "old line " + anchor.old : "new line " + anchor.new}</Text>
      <Text>{anchor.text}</Text>
      <TextField value={body} multiline placeholder="Inline comment" onChange={setBody} />
      <Button label="Post inline comment" disabled={busy || !body.trim()} onPress={() => run(async () => {
        await request("forge.comment", { ...input, index: anchor.index, body });
        setBody("");
        setAnchor(null);
        setPosted(true);
      })} />
    </Column> : null}
    {posted ? <Text>Inline comment posted.</Text> : null}
  </Column>;
}

function Review({ project, change, agentId, back }: {
  project: Project; change: Change; agentId: string | null; back: () => void;
}) {
  const { busy, error, run } = useOperation();
  const [files, setFiles] = useState<Files | null>(null);
  const [page, setPage] = useState(1);
  const [path, setPath] = useState("");
  const [body, setBody] = useState("");
  const [notice, setNotice] = useState("");
  const [verdict, setVerdict] = useState<Verdict>("comment");
  const id = { ...project, number: change.number };
  const load = (next: number) => run(async () => {
    setFiles(await request<Files>("forge.files", { ...id, page: next }));
    setPage(next);
    setPath("");
  });
  useEffect(() => { void load(1); }, []);
  const update = (method: string, input: object) => run(async () => {
    const state = await request<ReviewState>(method, { ...id, revision: files?.revision, ...input });
    setFiles((previous) => previous && { ...previous, ...state });
  });
  return <Column style={{ padding: 16, gap: 10 }}>
    <Row style={{ gap: 8 }}>
      <Button label="Back to inbox" disabled={busy} onPress={back} />
      <Button label="Open on forge" onPress={() => openUrl(change.url)} />
      <Button label="Refresh review" disabled={busy} onPress={() => load(page)} />
    </Row>
    <Text bold>#{change.number} {change.title}</Text>
    {error ? <Text>{error}</Text> : null}
    {busy && !files ? <Text muted>Loading files</Text> : null}
    {files ? <Column style={{ gap: 8 }}>
      <Text>{files.viewed.length} files viewed in this revision</Text>
      <TextField value={files.session ?? ""} placeholder="No linked session" onChange={() => {}} />
      <Row style={{ gap: 8 }}>
        <Button label="Link current session" disabled={busy || !agentId} onPress={() => update("forge.link", { session: agentId })} />
        <Button label="Unlink session" disabled={busy || !files.session} onPress={() => update("forge.link", { session: null })} />
      </Row>
      {files.paths.map((entry) => <Row key={entry} style={{ gap: 8 }}>
        <Button label={entry} disabled={busy} onPress={() => setPath(entry)} />
        <Switch label="Viewed" disabled={busy} value={files.viewed.includes(entry)}
          onChange={(value) => update("forge.viewed", { path: entry, page, value })} />
      </Row>)}
      <Row style={{ gap: 8 }}>
        <Button label="Previous files" disabled={busy || page === 1} onPress={() => load(page - 1)} />
        <Button label="Next files" disabled={busy || !files.more} onPress={() => load(page + 1)} />
      </Row>
      {path ? <FileDiff key={files.revision + ":" + path} input={{ ...id, page, path, revision: files.revision }} open={files.open} /> : null}
      {files.open ? <Column style={{ gap: 8 }}>
        <Divider />
        <Text bold>Submit review</Text>
        <Row style={{ gap: 8 }}>
          <Button label="Comment" disabled={busy || verdict === "comment"} onPress={() => setVerdict("comment")} />
          <Button label="Approve" disabled={busy || verdict === "approve"} onPress={() => setVerdict("approve")} />
          {project.provider === "github" ? <Button label="Request changes" disabled={busy || verdict === "request_changes"}
            onPress={() => setVerdict("request_changes")} /> : null}
        </Row>
        {project.provider === "github" || verdict !== "approve" ?
          <TextField value={body} multiline placeholder="Review summary" onChange={setBody} /> : null}
        <Button label={verdict === "approve" ? "Submit approval" : verdict === "comment" ? "Submit comment review" : "Submit change request"}
          disabled={busy || (verdict !== "approve" && !body.trim())} onPress={() => run(async () => {
            await request("forge.submit", { ...id, revision: files.revision, verdict, body });
            setBody("");
            setNotice("Review submitted.");
          })} />
        {notice ? <Text>{notice}</Text> : null}
      </Column> : <Text muted>This review is closed.</Text>}
    </Column> : null}
  </Column>;
}

function Inbox({ project, agentId }: { project: Project; agentId: string | null }) {
  const { busy, error, run } = useOperation();
  const [result, setResult] = useState<InboxResult | null>(null);
  const [scope, setScope] = useState<State>("open");
  const [page, setPage] = useState(1);
  const [search, setSearch] = useState("");
  const [applied, setApplied] = useState("");
  const [change, setChange] = useState<Change | null>(null);
  const load = (state: State, next: number, query: string) => run(async () => {
    setResult(await request<InboxResult>("forge.inbox", { ...project, state, page: next, search: query }));
    setScope(state);
    setPage(next);
    setApplied(query);
  });
  useEffect(() => { void load("open", 1, ""); }, []);
  if (change) return <Review project={project} change={change} agentId={agentId} back={() => setChange(null)} />;
  return <Column style={{ gap: 8 }}>
    <Row style={{ gap: 8 }}>
      <Button label="Open" disabled={busy || scope === "open"} onPress={() => load("open", 1, applied)} />
      <Button label="Closed" disabled={busy || scope === "closed"} onPress={() => load("closed", 1, applied)} />
      <Button label="All" disabled={busy || scope === "all"} onPress={() => load("all", 1, applied)} />
      <Button label="Refresh" disabled={busy} onPress={() => load(scope, page, applied)} />
    </Row>
    <Row style={{ gap: 8 }}>
      <TextField value={search} placeholder="Filter by title, author, or number" onChange={setSearch} />
      <Button label="Apply filter" disabled={busy} onPress={() => load(scope, 1, search)} />
    </Row>
    {error ? <Text>{error}</Text> : null}
    {busy && !result ? <Text muted>Loading inbox</Text> : null}
    {result?.changes.map((item) => <Button key={item.number} disabled={busy}
      label={"#" + item.number + " " + item.title + " · " + item.author} onPress={() => setChange(item)} />)}
    {result && result.changes.length === 0 ? <Text muted>No matching changes on this page.</Text> : null}
    <Row style={{ gap: 8 }}>
      <Button label="Previous changes" disabled={busy || page === 1} onPress={() => load(scope, page - 1, applied)} />
      <Button label="Next changes" disabled={busy || !result?.more} onPress={() => load(scope, page + 1, applied)} />
    </Row>
  </Column>;
}

function ForgePage({ agentId }: PlaceProps) {
  const { busy, error, run } = useOperation();
  const [projects, setProjects] = useState<Project[] | null>(null);
  const [project, setProject] = useState<Project | null>(null);
  const load = () => run(async () => {
    const result = await request<{ projects: Project[] }>("forge.projects");
    setProjects(result.projects);
    setProject(result.projects[0] ?? null);
  });
  useEffect(() => { void load(); }, []);
  return <Column style={{ padding: 16, gap: 10 }}>
    <Button label="Smart Commit" onPress={() => openPage("smart-commit")} />
    {error ? <Text>{error}</Text> : null}
    {busy ? <Text muted>Loading projects</Text> : null}
    {!projects && !busy ? <Button label="Retry projects" onPress={load} /> : null}
    {projects?.length === 0 ? <Text>Configure GitHub repositories or GitLab projects in the daemon environment.</Text> : null}
    {projects?.map((entry) => <Button key={entry.provider + ":" + entry.project}
      label={entry.provider + " / " + entry.project} disabled={entry === project} onPress={() => setProject(entry)} />)}
    {project ? <Inbox key={project.provider + ":" + project.project} project={project} agentId={agentId} /> : null}
  </Column>;
}

interface CommitPlan { revision: string; groups: { id: string; paths: string[]; message: string }[] }

function SmartCommitPanel({ workspaceId }: { workspaceId: string }) {
  const { busy, error, run } = useOperation();
  const [plan, setPlan] = useState<CommitPlan | null>(null);
  const [selected, setSelected] = useState("");
  const [message, setMessage] = useState("");
  const [committed, setCommitted] = useState("");
  const refresh = async () => {
    setSelected("");
    setPlan(null);
    setPlan(await request<CommitPlan>("forge.smart_commit.plan", { workspaceId }));
  };
  useEffect(() => { void run(refresh); }, []);
  return <Column style={{ padding: 16, gap: 10 }}>
    <Row style={{ gap: 8 }}>
      <Text bold>Smart Commit</Text>
      <Button label="Refresh plan" disabled={busy} onPress={() => run(refresh)} />
    </Row>
    {committed ? <Text>Created commit {committed.slice(0, 12)}</Text> : null}
    {error ? <Text>{error}</Text> : null}
    {!plan && busy ? <Text muted>Inspecting workspace changes</Text> : null}
    {plan?.groups.length === 0 ? <Text muted>No committable workspace changes.</Text> : null}
    {plan?.groups.map((group) => <Column key={group.id} style={{ gap: 6 }}>
      <Divider />
      <Text bold>{group.message}</Text>
      {group.paths.map((path) => <Text key={path} muted>{path}</Text>)}
      {selected === group.id ? <Column style={{ gap: 6 }}>
        <TextField value={message} placeholder="Conventional Commit subject" onChange={setMessage} />
        <Text muted>Commits the working-tree contents of the listed files.</Text>
        <Row style={{ gap: 8 }}>
          <Button label="Create local commit" disabled={busy || !message.trim()} onPress={() => run(async () => {
            const result = await request<{ commit: string }>("forge.smart_commit.apply",
              { workspaceId, revision: plan.revision, group: group.id, message });
            setCommitted(result.commit);
            await refresh();
          })} />
          <Button label="Cancel" disabled={busy} onPress={() => setSelected("")} />
        </Row>
      </Column> : <Button label="Review commit" disabled={busy} onPress={() => {
        setSelected(group.id);
        setMessage(group.message);
      }} />}
    </Column>)}
  </Column>;
}

function SmartCommitPage({ workspaceId }: PlaceProps) {
  return workspaceId ? <SmartCommitPanel key={workspaceId} workspaceId={workspaceId} />
    : <Text>Select a Git workspace.</Text>;
}

export default function contribute(ui: HexuUi) {
  ui.page({ id: "smart-commit", title: "Smart Commit", icon: "GitCommit", Component: SmartCommitPage });
  ui.action({ id: "forge.smart-commit", title: "Open Smart Commit", slash: "smart-commit", run: () => openPage("smart-commit") });
  ui.page({ id: "inbox", title: "Forge", icon: "GitPullRequest", Component: ForgePage });
  ui.action({ id: "forge.open", title: "Open forge inbox", slash: "forge", run: () => openPage("inbox") });
}
