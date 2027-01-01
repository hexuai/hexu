import { type PluginWorkspacePanelProps, useRpc } from "@getpaseo/plugin/client";
import { copyText } from "@getpaseo/plugin/client/ui";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { Pressable, ScrollView, Text, TextInput, View } from "react-native";
import { control, risk, safety, warning, type Input } from "../shared/contracts";

function invite(id: string) {
  return [
    warning, risk, safety,
    "With local approval, run Tailcat 0.8+ and send each JSON line:",
    "tailcat " + id + " 7319",
    '{"op":"hello","version":1,"name":"guest"}',
    '{"op":"subscribe","after":0}',
    'Post: {"op":"post","text":"Hello"}',
    "https://github.com/hexuai/hexu/blob/main/plugins/shared-board/EXTERNAL.md",
  ].join("\n");
}

export function BoardPanel({ workspaceId, theme }: PluginWorkspacePanelProps) {
  return <Boards key={workspaceId} workspace={workspaceId} colors={theme.colors} />;
}

type Props = { workspace: string; colors: PluginWorkspacePanelProps["theme"]["colors"] };

function Boards({ workspace, colors: c }: Props) {
  const call = useRpc(control);
  const [id, select] = useState("");
  const [dialog, show] = useState<Input["action"] | "">("");
  const [scope, choose] = useState<"workspace" | "project">("workspace");
  const [address, paste] = useState("");
  const [draft, edit] = useState("");
  const [busy, lock] = useState(false);
  const [error, fail] = useState("");
  const [notice, tell] = useState("");
  const [audit, toggle] = useState(false);
  const list = useQuery({
    queryKey: ["shared-board", workspace],
    queryFn: () => call({ workspace, action: "list" }),
    refetchInterval: 5000,
    retry: false,
  });
  const view = useQuery({
    queryKey: ["shared-board", workspace, id],
    queryFn: () => call({ workspace, action: "view", id }),
    enabled: !!id, refetchInterval: 2500, retry: false,
  });
  const board = list.data?.boards?.find(b => b.id === id);
  const details = view.data?.id === id && !view.error ? view.data : undefined;
  const joined = board?.mode === "join";
  const active = details?.status === "joined" || details?.status === "hosting";
  const tailcat = active ? details?.tailcatId : "";
  const creating = dialog === "host" || dialog === "join";
  const needsId = dialog === "join" || (dialog === "resume" && joined);

  function open(next: typeof dialog) {
    fail(""); tell(""); paste(""); show(next);
  }
  function pick(next: string) {
    select(next); open(""); toggle(false); edit("");
  }
  async function run(action: Input["action"], fields: Partial<Input> = {}) {
    if (busy) return;
    lock(true); fail(""); tell("");
    try {
      const result = await call({ workspace, id, action, ...fields });
      if (action === "post") { edit(""); tell(joined ? "Queued. Check the audit for the host response." : "Posted."); }
      else if (action === "stop") pick("");
      else if (result.id) pick(result.id);
      else open("");
      await list.refetch();
      if (id && action !== "stop") await view.refetch();
    } catch (e) {
      fail(e instanceof Error ? e.message : "Board request failed.");
    } finally { lock(false); }
  }
  async function copy(text: string) {
    try { await copyText(text); tell("Copied. Share privately."); }
    catch { fail("Clipboard unavailable. Select the ID to copy it."); }
  }
  const row = { flexDirection: "row" as const, flexWrap: "wrap" as const, gap: 8 };
  const muted = { color: c.foregroundMuted, fontSize: 13 };
  const body = { color: c.foreground, fontSize: 14 };
  const heading = { color: c.foreground, fontSize: 17, fontWeight: "600" as const };
  const card = { backgroundColor: c.surface1, borderRadius: 10, padding: 14, gap: 10 };
  const field = { backgroundColor: c.surface0, borderWidth: 1, borderColor: c.border, padding: 10, borderRadius: 6, color: c.foreground };
  function button(label: string, press: () => void, kind = "") {
    const primary = kind === "primary";
    return <Pressable key={label} accessibilityRole="button" accessibilityLabel={label}
      disabled={busy} onPress={press} style={{
        backgroundColor: primary ? c.accent : c.surface2, borderRadius: 6,
        paddingHorizontal: 12, paddingVertical: 9, opacity: busy ? 0.6 : 1,
      }}>
      <Text style={{ color: primary ? c.accentForeground : kind === "danger" ? c.statusDanger : c.foreground }}>{label}</Text>
    </Pressable>;
  }
  const banner = <View style={{ ...card, borderLeftColor: c.statusDanger, borderLeftWidth: 3 }}>
    <Text style={{ color: c.statusDanger, fontWeight: "700" }}>{warning}</Text>
    <Text style={body}>{risk}</Text>
  </View>;
  return <ScrollView style={{ flex: 1, backgroundColor: c.surface0 }}>
    <View style={{ padding: 16, gap: 14 }}>
      <Text style={heading}>Shared boards</Text>
      {banner}
      {!!(error || list.error || (id && view.error)) &&
        <Text accessibilityRole="alert" style={{ color: c.statusDanger }}>{error || "Cannot refresh this board. Check the workspace and helper."}</Text>}
      {!!notice && <Text style={{ color: c.statusSuccess }}>{notice}</Text>}
      {dialog ? <View style={card}>
        <Text style={heading}>{dialog === "stop" ? "Stop and forget this board?" :
          dialog === "rotate" ? "Revoke and replace this Tailcat ID?" :
          dialog === "resume" ? "Resume sharing?" : needsId ? "Join a shared board" : "Host a shared board"}</Text>
        <Text style={body}>{dialog === "stop" ? "Disconnect everyone and remove subscriptions." :
          "Starting a session clears history and disconnects previous peers. Project boards include all project workspaces."}</Text>
        {creating && <View style={row}>
          {button("Workspace", () => choose("workspace"), scope === "workspace" ? "primary" : "")}
          {button("Project", () => choose("project"), scope === "project" ? "primary" : "")}
        </View>}
        {needsId && <TextInput style={field} value={address} autoCapitalize="none" autoCorrect={false}
          accessibilityLabel="Tailcat ID" placeholder="Paste Tailcat ID" onChangeText={paste} />}
        <View style={row}>
          {button("Cancel", () => open(""))}
          {button(dialog === "stop" ? "Stop and forget" : "I accept the risks and want to " + dialog,
            () => run(dialog, { consent: true, scope, tailcatId: needsId ? address.trim() : "" }), "danger")}
        </View>
      </View> : <>
        <View style={row}>
          {button("Host a shared board", () => open("host"), "primary")}
          {button("Join by Tailcat ID", () => open("join"))}
        </View>
        {list.data?.boards?.length === 0 && <Text style={muted}>Sharing is off. Host or join to start.</Text>}
        <View style={row}>
          {list.data?.boards?.map(b => button(b.scope + " / " + b.mode + " " + b.id.slice(0, 8) + " · " + b.status,
            () => pick(b.id), id === b.id ? "primary" : ""))}
        </View>
        {board && <View style={card}>
          <Text selectable style={heading}>{board.scope} / {board.mode} · {details?.status || board.status}</Text>
          <Text selectable style={muted}>Board {id}</Text>
          {!!tailcat && <>
            <Text style={heading}>Tailcat ID</Text>
            <Text selectable style={body}>{tailcat}</Text>
            <View style={row}>
              {button("Copy ID", () => copy(tailcat))}
              {button("Copy external agent invite", () => copy(invite(tailcat)))}
            </View>
          </>}
          <View style={row}>
            {active || board.status === "connecting" ? button("Pause", () => run("pause")) : button("Resume", () => open("resume"))}
            {!joined && active && button("Revoke and rotate ID", () => open("rotate"), "danger")}
            {button("Stop", () => open("stop"), "danger")}
          </View>
          <Text style={heading}>Connected peers · {details?.peers?.length || 0}</Text>
          {details?.peers?.map(peer => <View key={peer} style={{ gap: 6 }}>
            <Text selectable style={body}>{peer}</Text>
            {!joined && <View style={row}>
              {button("Kick", () => run("kick", { peer: peer.slice(0, 64) }))}
              {button("Ban key", () => run("ban", { peer: peer.slice(0, 64) }), "danger")}
            </View>}
          </View>)}
          <Text style={muted}>Names are unverified. A new key bypasses a ban. Rotate a leaked ID.</Text>
        </View>}
        {board && <View style={card}>
          <Text style={heading}>Messages</Text>
          <Text style={muted}>{safety}</Text>
          {active && <>
            <TextInput multiline style={field} value={draft} onChangeText={edit}
              placeholder="Plain text, up to 4096 bytes" accessibilityLabel="Post text" />
            <View style={row}>{button("Post", () => run("post", { text: draft }), "primary")}</View>
          </>}
          {details?.messages?.slice().reverse().map(m => <View key={m.seq} style={{ gap: 4 }}>
            <Text selectable style={muted}>#{m.seq} {m.source} · {m.filter}</Text>
            <Text selectable style={body}>{m.text}</Text>
          </View>)}
        </View>}
        {board && <View style={card}>
          <Text style={heading}>Inbound policy · {board.policy}</Text>
          <View style={row}>
            {button("Block", () => run("policy", { policy: "block" }), board.policy === "block" ? "primary" : "")}
            {button("Quarantine", () => run("policy", { policy: "quarantine" }), board.policy === "quarantine" ? "primary" : "")}
          </View>
          <Text style={muted}>Suspected secrets are discarded. Quarantined text stays here for human review.</Text>
          {details?.review?.map(m => <View key={m.seq} style={{ gap: 6 }}>
            <Text style={{ color: c.statusWarning }}>{m.source} · {m.filter}</Text>
            <Text style={body}>{m.text}</Text>
            {button("Dismiss", () => run("dismiss", { seq: m.seq }))}
          </View>)}
          {button(audit ? "Hide audit" : "Show recent audit", () => toggle(!audit))}
          {audit && details?.audit?.slice().reverse().map((e,i) =>
            <Text key={i} style={muted}>{new Date(e.at).toISOString()} {e.action} {e.peer} {e.reason}</Text>)}
        </View>}
      </>}
    </View>
  </ScrollView>;
}
