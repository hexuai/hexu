import type { PluginClientContext, PluginScreenProps } from "@getpaseo/plugin/client";
import { useEffect, useRef, useState } from "react";
import { ScrollView, Text, TextInput, View } from "react-native";
import { Button, WorkspacePicker, useCall } from "./client/common";
import { statuses, total, type Card, type Status } from "./shared/model";

const labels = { backlog: "Backlog", in_progress: "In Progress", review: "Review", done: "Done" };
interface BoardData { cards: Card[]; total: { tokens: number; micros: number } }

function CardView({ card, cards, workspaceId, busy, run, agentId }: {
  card: Card; cards: Card[]; workspaceId: string; busy: boolean; agentId?: string;
  run: (operation: () => Promise<unknown>) => Promise<boolean>;
}) {
  const claim = useCall("kanban_claim");
  const move = useCall("kanban_move");
  const subtask = useCall("kanban_subtask");
  const [expanded, setExpanded] = useState(false);
  const [task, setTask] = useState("");
  const input = { workspaceId, id: card.id, revision: card.revision, actor: agentId };
  const blocked = card.dependencies.some((id) => cards.find((item) => item.id === id)?.status !== "done");
  const spend = total([card]);
  return <View style={{ borderWidth: 1, borderRadius: 8, padding: 10, gap: 7 }}>
    <Text style={{ fontWeight: "bold", fontSize: 15 }}>{card.title}</Text>
    <Text>{card.assignee ?? "Unassigned"}</Text>
    {card.tags.length ? <Text>{card.tags.join(" · ")}</Text> : null}
    {card.dependencies.map((id) => {
      const dependency = cards.find((item) => item.id === id);
      return <Text key={id}>{(dependency?.status === "done" ? "Completed: " : "Blocked by: ") + (dependency?.title ?? id)}</Text>;
    })}
    <Text>{spend.tokens + " tokens · $" + (spend.micros / 1000000).toFixed(4)}</Text>
    <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 5 }}>
      {card.status === "backlog" && !card.assignee ? <Button label="Claim" disabled={busy || blocked}
        onPress={() => run(() => claim(input))} /> : null}
      <Button label={expanded ? "Hide details" : "Details"} onPress={() => setExpanded(!expanded)} />
    </View>
    {expanded ? <View style={{ gap: 7 }}>
      {card.description ? <Text>{card.description}</Text> : null}
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 5 }}>
        {statuses.filter((status) => status !== card.status && (status !== "in_progress" || card.assignee))
          .map((status) => <Button key={status} label={"Move to " + labels[status]} disabled={busy || !!card.assignee && card.assignee !== (agentId ?? "Workspace user")}
            onPress={() => run(() => move({ ...input, status }))} />)}
      </View>
      {card.subtasks.map((item, index) => <Button key={index} label={(item.done ? "Done: " : "To do: ") + item.title}
        disabled={busy} onPress={() => run(() => subtask({ ...input, index, done: !item.done }))} />)}
      <TextInput accessibilityLabel="Subtask title" placeholder="Subtask title" value={task} onChangeText={setTask} maxLength={200} />
      <Button label="Add subtask" disabled={busy || !task.trim()} onPress={async () => {
        if (await run(() => subtask({ ...input, task }))) setTask("");
      }} />
      {card.log.map((note, index) => <Text key={index}>{note.actor + ": " + note.text}</Text>)}
    </View> : null}
  </View>;
}

function Board({ workspaceId, compact }: { workspaceId: string; compact: boolean }) {
  const list = useCall<BoardData>("kanban_list");
  const add = useCall("kanban_add");
  const [board, setBoard] = useState<BoardData | null>(null);
  const [filter, setFilter] = useState<Status | "all">("all");
  const [title, setTitle] = useState("");
  const [agentId, setAgentId] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const running = useRef(false);
  const version = useRef(0);
  const active = useRef(true);
  async function load() {
    const request = ++version.current;
    const result = await list({ workspaceId });
    if (active.current && version.current === request) setBoard(result);
  }
  useEffect(() => {
    active.current = true;
    void load().catch((failure) => { if (active.current) setError(String(failure)); });
    const timer = setInterval(() => {
      if (!running.current) void load().catch(() => {});
    }, 5000);
    return () => {
      active.current = false;
      clearInterval(timer);
    };
  }, []);
  async function run(operation: () => Promise<unknown>) {
    if (running.current) return false;
    running.current = true;
    setBusy(true);
    setError("");
    let saved = false;
    try {
      await operation();
      saved = true;
    } catch (failure) {
      if (active.current) setError(String(failure));
    }
    try { await load(); } catch (failure) {
      if (active.current && saved) setError("Saved. Refresh failed: " + String(failure));
    } finally {
      running.current = false;
      if (active.current) setBusy(false);
    }
    return active.current && saved;
  }

  return <View style={{ gap: 12 }}>
    <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8, alignItems: "center" }}>
      <TextInput accessibilityLabel="Card title" placeholder="New card title" value={title} maxLength={200}
        onChangeText={setTitle} style={{ borderWidth: 1, padding: 7, borderRadius: 6, flexGrow: 1 }} />
      <Button label="Add card" disabled={busy || !title.trim()} onPress={async () => {
        if (await run(() => add({ workspaceId, title }))) setTitle("");
      }} />
      <Button label="Refresh" disabled={busy} onPress={() => {
        setError("");
        void load().catch((failure) => setError(String(failure)));
      }} />
    </View>
    <TextInput accessibilityLabel="Assignee for card actions" placeholder="Assignee for card actions (optional)"
      value={agentId} onChangeText={setAgentId} maxLength={200} style={{ borderWidth: 1, padding: 7, borderRadius: 6 }} />
    <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 5 }}>
      <Button label="All statuses" selected={filter === "all"} onPress={() => setFilter("all")} />
      {statuses.map((status) => <Button key={status} label={labels[status]} selected={status === filter} onPress={() => setFilter(status)} />)}
    </View>
    {error ? <Text accessibilityRole="alert">{error}</Text> : null}
    {!board && !error ? <Text>Loading board…</Text> : null}
    {board ? <View style={{ gap: 12 }}>
      <Text style={{ fontWeight: "bold" }}>{"Board cost · " + board.total.tokens + " tokens · $" + (board.total.micros / 1000000).toFixed(4)}</Text>
      <View style={{ flexDirection: compact ? "column" : "row", gap: 8 }}>
        {statuses.filter((status) => filter === "all" || filter === status).map((status) => {
          const cards = board.cards.filter((card) => card.status === status);
          return <View key={status} style={{ flex: 1, gap: 8, padding: 8, borderWidth: 1, borderRadius: 8 }}>
            <Text style={{ fontWeight: "bold", fontSize: 16 }}>{labels[status] + " (" + cards.length + ")"}</Text>
            {!cards.length ? <Text>No cards</Text> : null}
            {cards.map((card) => <CardView key={card.id} card={card} cards={board.cards} workspaceId={workspaceId}
              busy={busy} agentId={agentId.trim() || undefined} run={run} />)}
          </View>;
        })}
      </View>
    </View> : null}
  </View>;
}

function Screen({ params, layout }: PluginScreenProps) {
  const [workspaceId, setWorkspaceId] = useState(params?.workspaceId ?? "");
  return <ScrollView><View style={{ padding: 16, gap: 14 }}>
    <WorkspacePicker value={workspaceId} choose={setWorkspaceId} />
    {workspaceId ? <Board key={workspaceId} workspaceId={workspaceId} compact={layout?.compact ?? false} /> : null}
  </View></ScrollView>;
}

export default function contribute(client: PluginClientContext) {
  return client.addScreen({ id: "board", title: "Kanban", Component: Screen });
}
