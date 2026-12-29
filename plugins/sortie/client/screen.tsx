import { useRpc, type PluginScreenProps } from "@getpaseo/plugin/client";
import { copyText, Icon } from "@getpaseo/plugin/client/ui";
import { useEffect, useRef, useState, type RefObject } from "react";
import {
  AccessibilityInfo,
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
  startTerminal,
  workspaceChoices,
  type TerminalAction,
  type WorkspaceChoice,
  readSavedLog,
  type Failure,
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

type Theme = PluginScreenProps["theme"];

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

function Button({
  theme,
  title,
  label,
  onPress,
  disabled = false,
  expanded,
}: {
  theme: Theme;
  title: string;
  label?: string;
  onPress: () => void;
  disabled?: boolean;
  expanded?: boolean;
}) {
  const button = useRef<View>(null);
  useEffect(() => markDisabled(button.current, disabled), [disabled]);
  return (
    <Pressable
      ref={button}
      accessibilityRole="button"
      accessibilityLabel={label}
      // A browser drops keyboard focus from a button that gets the `disabled` prop.
      disabled={inTurboPaseo && disabled}
      aria-disabled={disabled}
      aria-expanded={expanded}
      onPress={() => {
        if (!disabled) onPress();
      }}
      style={({ pressed }) => ({
        minHeight: 48,
        justifyContent: "center",
        paddingHorizontal: 14,
        backgroundColor:
          pressed && !disabled ? theme.colors.surface2 : theme.colors.surface1,
        borderColor: theme.colors.border,
        borderWidth: 1,
        borderRadius: 8,
      })}
    >
      <Text
        style={{
          color: disabled
            ? theme.colors.foregroundMuted
            : theme.colors.foreground,
          fontWeight: "600",
        }}
      >
        {title}
      </Text>
    </Pressable>
  );
}

function MachineState({ state, theme }: { state: string; theme: Theme }) {
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
      <Icon
        name={machineIcons[state] ?? "MessageCircleQuestionMark"}
        size={16}
        color={theme.colors.foreground}
      />
      <Text style={{ color: theme.colors.foreground, fontWeight: "600" }}>
        {machineLabel(state)}
      </Text>
    </View>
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
        <Icon name="TriangleAlert" size={16} color={color} />
        <Text accessibilityRole="alert" style={{ color, flex: 1 }}>
          {failure.summary}
        </Text>
      </View>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
        {onRetry ? (
          <Button theme={theme} title="Retry" onPress={onRetry} />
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
    <View
      style={{
        gap: 10,
        padding: 14,
        borderWidth: 1,
        borderColor: theme.colors.border,
        borderRadius: 10,
        backgroundColor: theme.colors.surface1,
      }}
    >
      <Text
        accessibilityRole="header"
        style={{
          color,
          fontSize: theme.fontSize?.lg ?? 18,
          fontWeight: "700",
        }}
      >
        Saved run log
      </Text>
      <Text style={{ color: muted }}>
        Shows up to the last 200 saved lines. Logs may contain credentials.
      </Text>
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
      <Text accessibilityLiveRegion="polite" style={{ color: muted }}>
        {status}
      </Text>
      {error ? (
        <FailureNotice failure={error} theme={theme} onRetry={loadLog} />
      ) : null}
      {log ? (
        <View
          style={{
            gap: 8,
            padding: 12,
            borderRadius: 6,
            backgroundColor: theme.colors.surface0,
          }}
        >
          {log.truncated ? (
            <Text style={{ color: muted }}>Earlier lines are not shown.</Text>
          ) : null}
          {wrap ? text : <ScrollView horizontal>{text}</ScrollView>}
        </View>
      ) : null}
    </View>
  );
}

function SessionDetails({
  session,
  removed,
  theme,
  headingRef,
  onTerminal,
}: {
  session: Session;
  removed: boolean;
  theme: Theme;
  headingRef: RefObject<View | null>;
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
    ["Created", utc(session.created)],
    ["Repository", session.repo],
    ["Branch", session.branch],
  ].filter(([, value]) => value);

  return (
    <View style={{ gap: 14 }}>
      <View style={{ gap: 6 }}>
        <View
          ref={headingRef}
          tabIndex={-1}
          accessible
          accessibilityRole="header"
        >
          <Text
            style={{
              color,
              fontSize: theme.fontSize?.xl ?? 20,
              fontWeight: "700",
            }}
          >
            {session.name || session.id}
          </Text>
        </View>
        {removed ? (
          <Text style={{ color }}>
            This session is no longer in the list. These are its last known
            details.
          </Text>
        ) : null}
        <Text selectable style={{ color }}>{`Session ID: ${session.id}`}</Text>
        <View
          style={{
            flexDirection: "row",
            flexWrap: "wrap",
            alignItems: "center",
            gap: 8,
          }}
        >
          <Button theme={theme} title="Copy session ID" onPress={copyId} />
          <Text
            accessibilityLiveRegion="polite"
            style={{ color: theme.colors.foregroundMuted }}
          >
            {copied}
          </Text>
        </View>
        <Text style={{ color: theme.colors.foregroundMuted }}>
          {removed ? "Last known machine state" : "Machine state"}
        </Text>
        <MachineState state={session.machine} theme={theme} />
        {session.machineError ? (
          <Text selectable style={{ color }}>
            {session.machineError}
          </Text>
        ) : null}
        {facts.map(([label, value]) => (
          <Text key={label} style={{ color }}>{`${label}: ${value}`}</Text>
        ))}
      </View>
      {!removed ? (
        <SessionActions
          theme={theme}
          session={session}
          onTerminal={onTerminal}
        />
      ) : null}
      <SavedRunLog id={session.id} theme={theme} />
    </View>
  );
}

export function SortieScreen(props: PluginScreenProps) {
  const workspaceId = props.params.workspaceId || "";
  return <Sessions key={props.host.id + ":" + workspaceId} workspaceId={workspaceId} {...props} />;
}

function Sessions({ host, layout, navigation, theme, workspaceId }: PluginScreenProps & { workspaceId: string }) {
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
        failure = { summary: "Update Sortie on this daemon to show workspace sessions.", details: "" };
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

  const needle = query.trim().toLowerCase();
  const sessions = snapshot?.sessions ?? [];
  const filtered = sessions.filter((session) =>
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
  const pageCount = Math.max(1, Math.ceil(filtered.length / pageSize));
  const currentPage = Math.min(page, pageCount - 1);
  const visible = filtered.slice(
    currentPage * pageSize,
    (currentPage + 1) * pageSize
  );
  const listed = sessions.find((session) => session.id === openedId);
  const shown = listed ?? opened;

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
          <Text
            accessibilityRole="header"
            style={{
              color,
              fontSize: theme.fontSize?.["2xl"] ?? 24,
              fontWeight: "700",
            }}
          >
            {terminalAction
              ? terminalTitles[terminalAction]
              : shown
              ? "Session details"
              : "Sortie sessions"}
          </Text>
          <Text style={{ color: muted }}>{workspace?.name || `Host: ${host.label}`}</Text>
          <Text accessibilityLiveRegion="polite" style={{ color: muted }}>
            {refreshStatus}
          </Text>
          {snapshot ? (
            <Text style={{ color: muted }}>
              {`Data age: ${age(snapshot.updatedAt)}`}
            </Text>
          ) : null}
          <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
            {terminalAction ? (
              <Button
                theme={theme}
                title="Back"
                onPress={() => setTerminalAction(null)}
              />
            ) : !shown && (!workspaceId || workspace?.git) ? (
              <Button
                theme={theme}
                title="Launch session"
                onPress={() => setTerminalAction("launch")}
              />
            ) : null}
            {shown && !terminalAction ? (
              <Button
                theme={theme}
                title="Back to sessions"
                onPress={() => setOpened(null)}
              />
            ) : null}
            <Button
              theme={theme}
              title={loading ? "Refreshing…" : "Refresh sessions"}
              onPress={refresh}
              disabled={loading}
            />
          </View>
          {error ? (
            <FailureNotice failure={error} theme={theme} onRetry={refresh} />
          ) : null}
          {snapshot?.warning ? (
            <Text selectable style={{ color }}>
              {`Sortie warning: ${snapshot.warning}`}
            </Text>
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
            removed={!listed}
            theme={theme}
            headingRef={heading}
            onTerminal={setTerminalAction}
          />
        ) : snapshot ? (
          <View style={{ gap: 10 }}>
            <Text style={{ color, fontWeight: "600" }}>Search sessions</Text>
            <TextInput
              accessibilityLabel="Search sessions"
              placeholder="Name, ID, state, backend, profile, repo or branch"
              placeholderTextColor={muted}
              value={query}
              onChangeText={(value) => {
                setQuery(value);
                setPage(0);
              }}
              autoCapitalize="none"
              autoCorrect={false}
              style={{
                color,
                minHeight: 48,
                paddingHorizontal: 12,
                backgroundColor: theme.colors.surface1,
                borderColor: theme.colors.border,
                borderWidth: 1,
                borderRadius: 8,
              }}
            />
            {query ? (
              <View style={{ alignItems: "flex-start" }}>
                <Button
                  theme={theme}
                  title="Clear search"
                  onPress={() => {
                    setQuery("");
                    setPage(0);
                  }}
                />
              </View>
            ) : null}
            <Text accessibilityLiveRegion="polite" style={{ color: muted }}>
              {settledCount}
            </Text>
            {sessions.length === 0 ? (
              <Text style={{ color }}>
                {workspaceId ? "No Sortie sessions for this workspace branch." : "No Sortie sessions on this host."}
              </Text>
            ) : null}
            {sessions.length > 0 && filtered.length === 0 ? (
              <Text style={{ color }}>No sessions match your search.</Text>
            ) : null}
            {pageCount > 1 ? (
              <View
                style={{
                  flexDirection: "row",
                  flexWrap: "wrap",
                  alignItems: "center",
                  gap: 8,
                }}
              >
                <Button
                  theme={theme}
                  title="Previous page"
                  label={`Previous page, ${position}`}
                  onPress={() => setPage(currentPage - 1)}
                  disabled={currentPage === 0}
                />
                <Text style={{ color: muted }}>{`Page ${
                  currentPage + 1
                } of ${pageCount}`}</Text>
                <Button
                  theme={theme}
                  title="Next page"
                  label={`Next page, ${position}`}
                  onPress={() => setPage(currentPage + 1)}
                  disabled={currentPage + 1 === pageCount}
                />
              </View>
            ) : null}
            {visible.map((session) => (
              <Pressable
                key={session.id}
                ref={(card) => {
                  cards.current[session.id] = card;
                }}
                accessibilityRole="button"
                accessibilityLabel={`Open ${
                  session.name || session.id
                }, machine state ${session.machine}`}
                onPress={() => openSession(session)}
                style={({ pressed }) => ({
                  flexDirection: "row",
                  backgroundColor: pressed
                    ? theme.colors.surface2
                    : theme.colors.surface1,
                  borderWidth: 1,
                  borderColor: theme.colors.border,
                  borderRadius: 10,
                  padding: 12,
                })}
              >
                <View
                  style={{
                    flex: 1,
                    flexDirection: layout.compact ? "column" : "row",
                    justifyContent: "space-between",
                    gap: 8,
                  }}
                >
                  <View style={{ flexShrink: 1, gap: 4 }}>
                    <Text
                      numberOfLines={2}
                      style={{
                        color,
                        fontSize: theme.fontSize?.base ?? 14,
                        fontWeight: "700",
                      }}
                    >
                      {session.name || session.id}
                    </Text>
                    <Text numberOfLines={2} style={{ color: muted }}>
                      {[
                        session.backend,
                        session.profile,
                        session.repo,
                        utc(session.created),
                      ]
                        .filter(Boolean)
                        .join(" · ") || session.id}
                    </Text>
                  </View>
                  <MachineState state={session.machine} theme={theme} />
                </View>
              </Pressable>
            ))}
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
    <View style={{ gap: 8 }}>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
        <Button
          theme={theme}
          title={terminalTitles.attach}
          onPress={() => onTerminal("attach")}
        />
        <Button
          theme={theme}
          title={terminalTitles.follow}
          onPress={() => onTerminal("follow")}
        />
        {session.machine === "running" ? (
          <Button
            theme={theme}
            title={terminalTitles.stop}
            onPress={() => onTerminal("stop")}
          />
        ) : null}
        {session.machine !== "running" &&
        ["grok", "runpod"].includes(session.backend) ? (
          <Button
            theme={theme}
            title={terminalTitles.resume}
            onPress={() => onTerminal("resume")}
          />
        ) : null}
      </View>
      <View style={{ alignItems: "flex-start" }}>
        <Button
          theme={theme}
          title={terminalTitles.release}
          onPress={() => onTerminal("release")}
        />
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
  const [pickedWorkspace, setWorkspace] = useState<WorkspaceChoice | null>(null);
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
    minHeight: 48,
    paddingHorizontal: 12,
    borderColor: theme.colors.border,
    borderWidth: 1,
    borderRadius: 8,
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
        <View style={{ gap: 12 }}>
          {sessionName ? (
            <Text style={{ color }}>{`Session: ${sessionName}`}</Text>
          ) : null}
          {action === "follow" ? (
            <Text style={{ color: muted }}>
              Close the terminal to stop following the log. The workload keeps
              running.
            </Text>
          ) : null}
          {action === "stop" ? (
            <Text style={{ color: muted }}>
              This stops the workload and preserves its machine and files.
            </Text>
          ) : null}
          {action === "release" ? (
            <Text style={{ color: muted }}>
              Release removes the machine and may permanently delete its cloud
              conversation and files. Sortie’s safety checks still apply.
            </Text>
          ) : null}
          <Text accessibilityRole="header" style={{ color, fontWeight: "700" }}>
            Workspace terminal
          </Text>
          {workspace ? (
            <View style={{ gap: 6, alignItems: "flex-start" }}>
              <Text style={{ color }}>{workspace.name}</Text>
              {!fixedWorkspace ? (
                <Button
                  theme={theme}
                  title="Change workspace"
                  onPress={() => setWorkspace(null)}
                />
              ) : null}
            </View>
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
              <View style={{ alignItems: "flex-start" }}>
                <Button
                  theme={theme}
                  title={loading ? "Loading workspaces…" : "Search workspaces"}
                  onPress={findWorkspaces}
                  disabled={loading}
                />
              </View>
              {!loading && !choices.length ? (
                <Text style={{ color: muted }}>
                  No matching workspaces. Select a host with an active workspace
                  or change the search.
                </Text>
              ) : null}
              <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
                {choices.map((choice) => (
                  <Button
                    key={choice.id}
                    theme={theme}
                    title={choice.name}
                    onPress={() => setWorkspace(choice)}
                    disabled={launching && !choice.git}
                  />
                ))}
              </View>
              {more ? (
                <Text style={{ color: muted }}>
                  Refine the search to find more workspaces.
                </Text>
              ) : null}
            </View>
          )}
          {launching && workspace ? (
            <View style={{ gap: 8 }}>
              <Text style={{ color }}>{`Repository: ${
                workspace.project || workspace.name
              } · Branch: ${workspace.branch || "current checkout"}`}</Text>
              <Text
                accessibilityRole="header"
                style={{ color, fontWeight: "700" }}
              >
                Backend
              </Text>
              <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
                {launchBackends.map((choice) => (
                  <Button
                    key={choice}
                    theme={theme}
                    title={backend === choice ? `✓ ${choice}` : choice}
                    onPress={() => setBackend(choice)}
                  />
                ))}
              </View>
              <Text
                accessibilityRole="header"
                style={{ color, fontWeight: "700" }}
              >
                Profile
              </Text>
              <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
                {profiles.map((choice) => (
                  <Button
                    key={choice}
                    theme={theme}
                    title={profile === choice ? `✓ ${choice}` : choice}
                    onPress={() => setProfile(choice)}
                  />
                ))}
              </View>
              {!profiles.length ? (
                <Button
                  theme={theme}
                  title="Reload profiles"
                  onPress={getProfiles}
                />
              ) : null}
              <Text style={{ color: muted }}>
                The selected backend may charge for the machine. Sortie does not
                provide a cost estimate for this launch.
              </Text>
            </View>
          ) : null}
          {action === "release" ? (
            <TextInput
              accessibilityLabel={`Type ${sessionName} to confirm release`}
              placeholder={`Type ${sessionName} to confirm`}
              placeholderTextColor={muted}
              value={confirmation}
              onChangeText={setConfirmation}
              autoCapitalize="none"
              autoCorrect={false}
              style={inputStyle}
            />
          ) : null}
          <View style={{ alignItems: "flex-start" }}>
            <Button
              theme={theme}
              title={starting ? "Starting terminal…" : terminalTitles[action]}
              onPress={submit}
              disabled={!enabled}
            />
          </View>
        </View>
      )}
      {failure ? <FailureNotice failure={failure} theme={theme} /> : null}
    </View>
  );
}
