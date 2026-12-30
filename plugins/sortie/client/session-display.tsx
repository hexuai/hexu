import { useRpc } from "@getpaseo/plugin/client";
import { copyText, Icon } from "@getpaseo/plugin/client/ui";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Pressable, ScrollView, Text, View } from "react-native";
import {
  type TerminalAction,
  readSavedLog,
  type Failure,
  type MachineLoad,
  type SavedLog,
  type Session,
} from "../shared/contracts";
import {
  inTurboPaseo,
  type Theme,
  useAnnouncement,
  small,
  Button,
  IconButton,
  SectionTitle,
  Note,
  RowGroup,
  Fact,
} from "./controls";
import { unreachable, FailureNotice } from "./failure-notice";
import { SessionActions } from "./terminal-form";

const machineIcons: Record<string, string> = {
  running: "CirclePlay",
  stopped: "CircleStop",
  finished: "CircleCheck",
  refused: "TriangleAlert",
  failed: "CircleX",
};

function machineLabel(state: string) {
  return state.charAt(0).toUpperCase() + state.slice(1);
}

export function utc(time: string) {
  return /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}/.test(time)
    ? `${time.slice(0, 10)} ${time.slice(11, 16)} UTC`
    : time;
}

export function age(time: string) {
  const minutes = Math.floor((Date.now() - Date.parse(time)) / 60_000);
  if (!(minutes >= 1)) return "just now";
  if (minutes < 60) return `${minutes} min ago`;
  if (minutes < 48 * 60) return `${Math.floor(minutes / 60)} h ago`;
  return `${Math.floor(minutes / 1440)} days ago`;
}

function stateColor(state: string, theme: Theme) {
  if (state === "running") return theme.colors.statusSuccess;
  if (state === "failed") return theme.colors.statusDanger;
  if (state === "refused") return theme.colors.statusWarning;
  return theme.colors.foregroundMuted;
}

export function SessionRow({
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

export function SessionDetails({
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
