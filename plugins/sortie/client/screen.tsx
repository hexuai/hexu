import { managerTab } from "./web";
import { openExternalUrl, useRpc, type PluginScreenProps } from "@getpaseo/plugin/client";
import { Icon } from "@getpaseo/plugin/client/ui";
import { useEffect, useRef, useState } from "react";
import { ActivityIndicator, ScrollView, Text, TextInput, View } from "react-native";
import {
  listSessions,
  maxMachines,
  sortieManager,
  type TerminalAction,
  type WorkspaceChoice,
  type Failure,
  type Session,
  type Snapshot,
} from "../shared/contracts";
import {
  controlHeight,
  focusOn,
  useAnnouncement,
  small,
  Button,
  IconButton,
  SectionTitle,
  Note,
  EmptyState,
} from "./controls";
import { unreachable, FailureNotice } from "./failure-notice";
import { backendLabel, utc, SessionRow, SessionDetails } from "./session-display";
import { readLive, writeLive, useLoad, LoadOverview } from "./machine-load";
import { terminalTitles, TerminalForm, SessionActions } from "./terminal-form";

const pageSize = 12;

function Fleet({ theme, sessions, running }: {
  theme: PluginScreenProps["theme"];
  sessions: Session[];
  running: Session[];
}) {
  const { colors } = theme;
  const counts = (names: string[]) => {
    const totals = new Map<string, number>();
    for (const name of names) totals.set(name, (totals.get(name) ?? 0) + 1);
    return Array.from(totals.entries()).sort((a, b) => b[1] - a[1]);
  };
  const backends = counts(sessions.map((row) => backendLabel(row.backend)));
  const profiles = counts(running.map((row) => row.profile).filter(Boolean));
  return (
    <View style={{ gap: 10, padding: 12, borderRadius: 9, backgroundColor: colors.surface1,
      borderWidth: 1, borderColor: colors.border }}>
      <View style={{ flexDirection: "row", gap: 12 }}>
        {["Machines", "Running", "Profiles"].map((label, index) => (
          <View key={label} style={{ flex: 1, gap: 3 }}>
            <SectionTitle theme={theme}>{label}</SectionTitle>
            <Text style={{ fontSize: 22, fontWeight: "600",
              color: index === 1 ? colors.statusSuccess : colors.foreground }}>
              {String([sessions.length, running.length, profiles.length][index])}
            </Text>
          </View>
        ))}
      </View>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6 }}>
        {backends.map(([name, count]) => (
          <View key={name} style={{ paddingHorizontal: 9, paddingVertical: 4, borderRadius: 6,
            backgroundColor: colors.surface2 }}>
            <Text style={{ color: colors.accent, fontSize: small(theme), fontWeight: "600" }}>
              {name + "  " + count}
            </Text>
          </View>
        ))}
      </View>
      {profiles.length ? (
        <Note theme={theme}>
          {"Active · " + profiles.slice(0, 4).map(([name, count]) => name + " × " + count).join(" · ") +
            (profiles.length > 4 ? " +" + (profiles.length - 4) : "")}
        </Note>
      ) : null}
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
    return () => {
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
      session.specs,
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
    let tab: ReturnType<typeof managerTab> = null;
    try {
      if (!openBrowser) tab = managerTab();
      let reply = await startManager({});
      while (reply.pending) reply = await startManager({});
      if (reply.error) setManagerError(reply.error);
      else if (!/^http:\/\/127\.0\.0\.1:[0-9]{1,5}\/login#[a-zA-Z0-9_-]+$/.test(reply.url))
        throw new Error("Invalid Sortie Manager sign-in address.");
      else if (openBrowser) openBrowser(reply.url);
      else if (tab) {
        if (!tab.closed) tab.location.replace(reply.url);
        tab = null;
      } else await openExternalUrl(reply.url);
    } catch (error) {
      setManagerError(unreachable(error));
    }
    tab?.close();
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
    ? `${error ? "Stale, from" : "Updated"} ${utc(snapshot.updatedAt)}`
    : "";
  const title = terminalAction
    ? terminalTitles[terminalAction]
    : shown
    ? shown.name || shown.id
    : workspaceId
    ? "Sessions"
    : "Sortie sessions";
  const compactHeader = !shown && !terminalAction && (workspaceId !== "" || layout.compact);
  const actions = !terminalAction ? (
    <View style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 6 }}>
      {!shown ? (
        <Button
          theme={theme}
          icon="Globe"
          title="Open Sortie Manager"
          onPress={openManager}
          disabled={openingManager}
        />
      ) : null}
      <IconButton
        theme={theme}
        icon="RefreshCw"
        label={loading ? "Refreshing sessions" : "Refresh sessions"}
        onPress={refresh}
        disabled={loading}
      />
      {!shown && (!workspaceId || workspace?.git) ? (
        <Button
          theme={theme}
          kind="primary"
          icon="Plus"
          title="Launch"
          onPress={() => setTerminalAction("launch")}
        />
      ) : null}
    </View>
  ) : null;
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
          padding: workspaceId ? 10 : layout.compact ? 14 : 24,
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
                  fontSize: workspaceId ? 17 : 21,
                  fontWeight: "600",
                }}
              >
                {title}
              </Text>
            </View>
            {!compactHeader ? actions : null}
          </View>
          <Text
            accessibilityLiveRegion="polite"
            style={{ color: muted, fontSize: small(theme) }}
          >
            {[workspace?.name || host.label, freshness]
              .filter(Boolean)
              .join(" · ")}
          </Text>
          {compactHeader ? actions : null}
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
            {matching.length ? <Fleet theme={theme} sessions={matching} running={running} /> : null}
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
                  workspaceId && !workspace?.git
                    ? "Open a Git workspace to launch a machine."
                    : workspaceId
                    ? "Launch a machine to run this branch remotely."
                    : "Choose Launch to run a Git workspace on a remote machine."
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
                {group.rows.map((session) => (
                  <View key={session.id} style={{ gap: 6, marginBottom: 6 }}>
                    <SessionRow
                      theme={theme}
                      session={session}
                      load={loadFailure ? undefined : load?.machines.find(
                        (machine) => machine.id === session.id
                      )}
                      history={load?.history?.find((entry) => entry.id === session.id)}
                      rowRef={(row) => {
                        cards.current[session.id] = row;
                      }}
                      onPress={() => openSession(session)}
                    />
                    {!layout.compact && !workspaceId && group.isRunning ? (
                      <SessionActions quick theme={theme} session={session} onTerminal={(action) => {
                        openSession(session);
                        setTerminalAction(action);
                      }} />
                    ) : null}
                  </View>
                ))}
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
