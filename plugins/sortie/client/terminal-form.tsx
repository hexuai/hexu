import { useRpc, type PluginScreenProps } from "@getpaseo/plugin/client";
import { useEffect, useRef, useState } from "react";
import { Text, TextInput, View } from "react-native";
import {
  launchBackends,
  launchProfiles,
  startTerminal,
  workspaceChoices,
  type TerminalAction,
  type WorkspaceChoice,
  type Failure,
  type Session,
} from "../shared/contracts";
import {
  controlHeight,
  inTurboPaseo,
  type Theme,
  small,
  Button,
  IconButton,
  SectionTitle,
  Note,
  RowGroup,
  Fact,
} from "./controls";
import { unreachable, FailureNotice } from "./failure-notice";

export const terminalTitles: Record<TerminalAction, string> = {
  attach: "Attach",
  shell: "Open shell",
  sync: "Sync",
  follow: "Follow logs",
  launch: "Launch session",
  stop: "Stop workload",
  resume: "Resume machine",
  release: "Release machine",
};

export function SessionActions({
  quick = false,
  theme,
  session,
  onTerminal,
}: {
  quick?: boolean;
  theme: Theme;
  session: Session;
  onTerminal: (action: TerminalAction) => void;
}) {
  const running = session.machine === "running";
  const resume = !running && ["grok", "runpod"].includes(session.backend);
  function action(
    key: TerminalAction,
    icon: string,
    kind: "primary" | "secondary" | "danger" = "secondary"
  ) {
    return (
      <Button
        theme={theme}
        kind={kind}
        icon={icon}
        title={terminalTitles[key]}
        onPress={() => onTerminal(key)}
      />
    );
  }
  return (
    <View style={{ gap: 10 }}>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
        {running ? action("shell", "SquareTerminal", "primary") : null}
        {running ? action("sync", "RefreshCw") : null}
        {resume ? action("resume", "CirclePlay", "primary") : null}
        {action("attach", "Server")}
        {quick ? null : action("follow", "FileText")}
      </View>
      {quick ? null : <>
        <View style={{ height: 1, backgroundColor: theme.colors.border }} />
        <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
          {running ? action("stop", "CircleStop") : null}
          {action("release", "Trash2", "danger")}
        </View>
      </>}
    </View>
  );
}

const explanations: Partial<Record<TerminalAction, string>> = {
  sync: "Upload this workspace to ~/sortie-sync on the machine. Matching files are overwritten. Check for secrets before uploading.",
  shell: "Start an SSH shell in a new workspace terminal.",
  follow:
    "Close the terminal to stop following the log. The workload keeps running.",
  stop: "This stops the workload and preserves its machine and files.",
  release:
    "Release removes the machine and may permanently delete its files and associated conversation. Sortie’s safety checks still apply.",
};

function Choices({
  theme,
  title,
  options,
  value,
  onChange,
}: {
  theme: Theme;
  title: string;
  options: readonly string[];
  value: string;
  onChange: (value: string) => void;
}) {
  return (
    <View style={{ gap: 8 }}>
      <SectionTitle theme={theme}>{title}</SectionTitle>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
        {options.map((option) => (
          <Button
            key={option}
            theme={theme}
            title={option}
            icon={option === value ? "Check" : undefined}
            selected={option === value}
            onPress={() => onChange(option)}
          />
        ))}
      </View>
    </View>
  );
}

export function TerminalForm({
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
  const [pickedWorkspace, setWorkspace] = useState<WorkspaceChoice | null>(
    null
  );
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
    fontSize: small(theme),
    minHeight: controlHeight,
    paddingHorizontal: 10,
    borderColor: theme.colors.border,
    borderWidth: 1,
    borderRadius: 6,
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

  const requiresName =
    action === "release" ||
    (!inTurboPaseo && (action === "stop" || action === "sync"));
  const enabled =
    !!workspace &&
    !starting &&
    !started &&
    (launching ? workspace.git && !!profile && !!backend : !!session) &&
    (!requiresName || confirmation === sessionName);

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
        <View style={{ gap: 18 }}>
          {sessionName || explanations[action] ? (
            <View
              style={{
                gap: 6,
                padding: 12,
                borderRadius: 8,
                backgroundColor: theme.colors.surface1,
              }}
            >
              {sessionName ? (
                <Text style={{ color, fontWeight: "600" }}>{sessionName}</Text>
              ) : null}
              {explanations[action] ? (
                <Note theme={theme}>{explanations[action]}</Note>
              ) : null}
            </View>
          ) : null}
          <View style={{ gap: 8 }}>
            <SectionTitle theme={theme}>
              {workspace ? "Workspace" : "Choose a workspace"}
            </SectionTitle>
            {workspace ? (
              <RowGroup
                theme={theme}
                rows={[
                  <Fact
                    key="name"
                    theme={theme}
                    label="Name"
                    value={workspace.name}
                  >
                    {!fixedWorkspace ? (
                      <IconButton
                        theme={theme}
                        icon="Pencil"
                        label="Change workspace"
                        onPress={() => setWorkspace(null)}
                      />
                    ) : null}
                  </Fact>,
                  ...(launching
                    ? [
                        <Fact
                          key="repository"
                          theme={theme}
                          label="Repository"
                          value={workspace.project || workspace.name}
                        />,
                        <Fact
                          key="branch"
                          theme={theme}
                          label="Branch"
                          value={workspace.branch || "current checkout"}
                        />,
                      ]
                    : []),
                ]}
              />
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
                <View style={{ flexDirection: "row" }}>
                  <Button
                    theme={theme}
                    icon="Search"
                    title={
                      loading ? "Loading workspaces…" : "Search workspaces"
                    }
                    onPress={findWorkspaces}
                    disabled={loading}
                  />
                </View>
                {!loading && !choices.length ? (
                  <Note theme={theme}>
                    No matching workspaces. Select a host with an active
                    workspace or change the search.
                  </Note>
                ) : null}
                <View
                  style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}
                >
                  {choices.map((choice) => (
                    <Button
                      key={choice.id}
                      theme={theme}
                      icon="Folder"
                      title={choice.name}
                      onPress={() => setWorkspace(choice)}
                      disabled={launching && !choice.git}
                    />
                  ))}
                </View>
                {more ? (
                  <Note theme={theme}>
                    Refine the search to find more workspaces.
                  </Note>
                ) : null}
              </View>
            )}
          </View>
          {launching && workspace ? (
            <Choices
              theme={theme}
              title="Backend"
              options={launchBackends}
              value={backend}
              onChange={setBackend}
            />
          ) : null}
          {launching && workspace ? (
            <View style={{ gap: 8 }}>
              <Choices
                theme={theme}
                title="Profile"
                options={profiles}
                value={profile}
                onChange={setProfile}
              />
              {!profiles.length ? (
                <View style={{ flexDirection: "row" }}>
                  <Button
                    theme={theme}
                    icon="RefreshCw"
                    title="Reload profiles"
                    onPress={getProfiles}
                  />
                </View>
              ) : null}
            </View>
          ) : null}
          {requiresName ? (
            <View style={{ gap: 8 }}>
              <Note theme={theme}>{`Type ${sessionName} to confirm.`}</Note>
              <TextInput
                accessibilityLabel={`Type ${sessionName} to confirm ${terminalTitles[action]}`}
                placeholder={sessionName}
                placeholderTextColor={muted}
                value={confirmation}
                onChangeText={setConfirmation}
                autoCapitalize="none"
                autoCorrect={false}
                style={inputStyle}
              />
            </View>
          ) : null}
          <View style={{ gap: 8 }}>
            {launching && workspace ? (
              <Note theme={theme}>
                The selected backend may charge for the machine. Sortie does not
                provide a cost estimate for this launch.
              </Note>
            ) : null}
            <View style={{ flexDirection: "row" }}>
              <Button
                theme={theme}
                kind={
                  action === "release" || action === "stop"
                    ? "danger"
                    : "primary"
                }
                title={starting ? "Starting terminal…" : terminalTitles[action]}
                onPress={submit}
                disabled={!enabled}
              />
            </View>
          </View>
        </View>
      )}
      {failure ? <FailureNotice failure={failure} theme={theme} /> : null}
    </View>
  );
}
