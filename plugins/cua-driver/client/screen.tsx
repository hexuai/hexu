import { useRpc, type PluginScreenProps } from "@getpaseo/plugin/client";
import { useCallback, useEffect, useMemo, useState } from "react";
import { Image, Pressable, ScrollView, Text, View } from "react-native";
import {
  capturePreview,
  controlCua,
  getStatus,
  setConfig,
  setTarget,
  type ControlAction,
  type CuaStatus,
  type CuaTarget,
} from "../shared/contracts";

type Theme = PluginScreenProps["theme"]["colors"];
interface Scope {
  workspaceId?: string;
  agentId?: string;
}

const targetLabels: Record<CuaTarget, string> = {
  off: "Off",
  auto: "Let it choose",
  "this-computer": "This computer",
  "private-desktop": "Its own desktop",
};

function ActionButton({
  theme,
  label,
  active = false,
  disabled = false,
  onPress,
}: {
  theme: Theme;
  label: string;
  active?: boolean;
  disabled?: boolean;
  onPress: () => void;
}) {
  return (
    <Pressable
      disabled={disabled}
      onPress={onPress}
      style={{
        paddingHorizontal: 10,
        paddingVertical: 6,
        borderRadius: 6,
        borderWidth: 1,
        borderColor: active ? theme.accent : theme.border,
        backgroundColor: active ? theme.accent : theme.surface1,
        opacity: disabled ? 0.5 : 1,
      }}
    >
      <Text
        style={{
          color: active ? theme.accentForeground : theme.foreground,
          fontSize: 12,
          fontWeight: "600",
        }}
      >
        {label}
      </Text>
    </Pressable>
  );
}

const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

/** The current picture of a screen. The daemon answers when it changes, or after 8 seconds. */
function useLivePicture(
  target: "this-computer" | "private-desktop",
  live: boolean,
  scope: Scope,
): { uri: string | null; error: string | null } {
  const callPreview = useRpc(capturePreview);
  const { workspaceId, agentId } = scope;
  const [uri, setUri] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    setUri(null);
    setError(null);
    if (!live) return undefined;
    let stopped = false;
    void (async () => {
      let knownHash: string | undefined;
      while (!stopped) {
        try {
          const shot = await callPreview({
            workspaceId,
            agentId,
            target,
            maxDimension: 960,
            knownHash,
            waitMs: 8_000,
            intervalMs: 1_000,
          });
          if (stopped) return;
          setError(shot.ok ? null : shot.error ?? "No picture.");
          if (shot.ok && shot.base64) setUri(`data:${shot.mime ?? "image/png"};base64,${shot.base64}`);
          if (shot.ok) knownHash = shot.hash;
          await wait(shot.ok ? 500 : 3_000);
        } catch (err) {
          if (stopped) return;
          setError(err instanceof Error ? err.message : "No picture.");
          await wait(3_000);
        }
      }
    })();
    return () => {
      stopped = true;
    };
  }, [callPreview, target, live, workspaceId, agentId]);
  return { uri, error };
}

function LiveScreen({
  theme,
  target,
  live,
  idle,
  scope,
}: {
  theme: Theme;
  target: "this-computer" | "private-desktop";
  live: boolean;
  idle: string;
  scope: Scope;
}) {
  const { uri, error } = useLivePicture(target, live, scope);
  if (live && uri) {
    return (
      <Image
        accessibilityLabel={`Screen of ${targetLabels[target].toLowerCase()}`}
        source={{ uri }}
        style={{ width: "100%", height: "100%" }}
        resizeMode="contain"
      />
    );
  }
  return (
    <Text style={{ color: theme.foregroundMuted, fontSize: 12, textAlign: "center" }}>
      {live ? error ?? "Loading the screen" : idle}
    </Text>
  );
}

function TargetTile({
  theme,
  choice,
  selected,
  disabled,
  status,
  scope,
  onPress,
}: {
  theme: Theme;
  choice: CuaTarget;
  selected: boolean;
  disabled: boolean;
  status: CuaStatus;
  scope: Scope;
  onPress: () => void;
}) {
  const localLive = status.config.localControlEnabled && status.local.running;
  return (
    <Pressable
      accessibilityRole="radio"
      accessibilityLabel={targetLabels[choice]}
      accessibilityState={{ checked: selected, disabled }}
      disabled={disabled}
      onPress={onPress}
      style={{
        flexBasis: "45%",
        flexGrow: 1,
        borderRadius: 8,
        borderWidth: selected ? 2 : 1,
        borderColor: selected ? theme.accent : theme.border,
        overflow: "hidden",
      }}
    >
      <View
        style={{
          height: 130,
          padding: 6,
          alignItems: "center",
          justifyContent: "center",
          backgroundColor: theme.surface2,
        }}
      >
        {choice === "this-computer" ? (
          <LiveScreen
            theme={theme}
            target={choice}
            live={localLive}
            idle={status.config.localControlEnabled ? "Driver stopped" : "Local control is off"}
            scope={scope}
          />
        ) : choice === "private-desktop" ? (
          <LiveScreen
            theme={theme}
            target={choice}
            live={status.privateDesktop.state === "running"}
            idle={status.privateDesktop.state === "stopped" ? "Stopped" : "Not set up"}
            scope={scope}
          />
        ) : (
          <Text style={{ color: theme.foregroundMuted, fontSize: 12, textAlign: "center" }}>
            {choice === "off"
              ? "No screen, mouse or keyboard"
              : "Its desktop, else this computer"}
          </Text>
        )}
      </View>
      <Text style={{ color: theme.foreground, fontSize: 13, fontWeight: "600", padding: 8 }}>
        {selected ? "✓ " : ""}
        {targetLabels[choice]}
      </Text>
    </Pressable>
  );
}

const prerequisiteMarks = { ok: "✓", warning: "!", missing: "✕", blocked: "–" } as const;
const prerequisiteStates = {
  ok: "Ready",
  warning: "Needs attention",
  missing: "Missing",
  blocked: "Waiting",
} as const;

function SetupCard({
  theme,
  status,
  busy,
  onPull,
  onRecheck,
}: {
  theme: Theme;
  status: CuaStatus;
  busy: boolean;
  onPull: () => void;
  onRecheck: () => void;
}) {
  const pull = status.privateDesktop.pull;
  const color = {
    ok: theme.statusSuccess,
    warning: theme.statusWarning,
    missing: theme.statusDanger,
    blocked: theme.foregroundMuted,
  };
  return (
    <View style={{ gap: 8, padding: 10, borderRadius: 8, borderWidth: 1, borderColor: theme.border }}>
      <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
        <Text style={{ color: theme.foreground, fontWeight: "600", fontSize: 13 }}>Setup</Text>
        <ActionButton theme={theme} label="Recheck" disabled={busy} onPress={onRecheck} />
      </View>
      {(["this-computer", "private-desktop"] as const).map((target) => (
        <View key={target} style={{ gap: 6 }}>
          <Text style={{ color: theme.foregroundMuted, fontSize: 12 }}>{targetLabels[target]}</Text>
          {(status.prerequisites ?? [])
            .filter((item) => item.target === target)
            .map((item) => (
              <View key={item.id} style={{ gap: 4 }}>
                <Text style={{ color: theme.foreground, fontSize: 13 }}>
                  <Text style={{ color: color[item.state] }}>
                    {prerequisiteMarks[item.state]} {prerequisiteStates[item.state]}
                  </Text>{" "}
                  {item.label}
                </Text>
                <Text style={{ color: theme.foregroundMuted, fontSize: 12 }}>{item.detail}</Text>
                {item.command ? (
                  <Text selectable style={{ color: theme.foreground, fontFamily: "monospace", fontSize: 12 }}>
                    {item.command}
                  </Text>
                ) : null}
                {item.action === "pull_image" ? (
                  <ActionButton
                    theme={theme}
                    label={
                      pull?.active
                        ? `Downloading, ${pull.done} of ${pull.total} layers`
                        : "Pull desktop image"
                    }
                    disabled={busy || pull?.active === true}
                    onPress={onPull}
                  />
                ) : null}
                {item.id === "image" && pull?.error ? (
                  <Text style={{ color: theme.statusDanger, fontSize: 12 }}>{pull.error}</Text>
                ) : null}
              </View>
            ))}
        </View>
      ))}
    </View>
  );
}

export function CuaScreen({ theme: hostTheme, params }: PluginScreenProps) {
  const theme = hostTheme.colors;
  const workspaceId =
    typeof params?.workspaceId === "string" ? params.workspaceId : undefined;
  const agentId =
    typeof params?.agentId === "string" ? params.agentId : undefined;

  const scope = useMemo<Scope>(() => ({ workspaceId, agentId }), [workspaceId, agentId]);

  const callStatus = useRpc(getStatus);
  const callSetTarget = useRpc(setTarget);
  const callSetConfig = useRpc(setConfig);
  const callControl = useRpc(controlCua);

  const [status, setStatus] = useState<CuaStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [slow, setSlow] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(
    async (force = false) => {
      setBusy(true);
      setError(null);
      try {
        const next = await callStatus({ workspaceId, agentId, refresh: force });
        setStatus(next);
      } catch (err) {
        setError(err instanceof Error ? err.message : "Could not load the status.");
      } finally {
        setBusy(false);
      }
    },
    [callStatus, workspaceId, agentId],
  );

  useEffect(() => {
    void refresh(false);
  }, [refresh]);

  const waiting = !status && !error;
  useEffect(() => {
    setSlow(false);
    if (!waiting) return undefined;
    const timer = setTimeout(() => setSlow(true), 20_000);
    return () => clearTimeout(timer);
  }, [waiting, refresh]);

  const pulling = status?.privateDesktop.pull?.active === true;
  useEffect(() => {
    if (!pulling) return undefined;
    const timer = setInterval(() => {
      callStatus({ workspaceId, agentId }).then(setStatus, () => {});
    }, 2_000);
    return () => clearInterval(timer);
  }, [pulling, callStatus, workspaceId, agentId]);

  const chooseTarget = async (target: CuaTarget) => {
    setBusy(true);
    setError(null);
    setMessage(null);
    try {
      const scope = agentId ? "agent" : workspaceId ? "workspace" : "global";
      const next = await callSetTarget({ scope, target, workspaceId, agentId });
      setStatus(next);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to update target.");
    } finally {
      setBusy(false);
    }
  };

  const updateConfig = async (patch: Parameters<typeof callSetConfig>[0]["patch"]) => {
    setBusy(true);
    setError(null);
    setMessage(null);
    try {
      const next = await callSetConfig({ patch, workspaceId, agentId });
      setStatus(next);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to update config.");
    } finally {
      setBusy(false);
    }
  };

  const runControl = async (action: ControlAction) => {
    setBusy(true);
    setError(null);
    setMessage(null);
    try {
      const res = await callControl({ action, workspaceId, agentId });
      setStatus(res.status);
      if (res.ok) setMessage(res.message);
      else setError(res.message ?? "Action failed.");
    } catch (err) {
      setError(err instanceof Error ? err.message : "Action failed.");
    } finally {
      setBusy(false);
    }
  };

  return (
    <ScrollView
      style={{ flex: 1, backgroundColor: theme.surface0 }}
      contentContainerStyle={{ padding: 12, gap: 12 }}
    >
      <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
        <Text style={{ color: theme.foreground, fontSize: 16, fontWeight: "700" }}>
          Computer Use
        </Text>
        <ActionButton
          theme={theme}
          label="Refresh"
          disabled={busy}
          onPress={() => void refresh(true)}
        />
      </View>

      {error ? (
        <Text style={{ color: theme.statusDanger, fontSize: 12 }}>{error}</Text>
      ) : null}
      {message ? (
        <Text style={{ color: theme.foregroundMuted, fontSize: 12 }}>{message}</Text>
      ) : null}

      {status ? (
        <>
          <View style={{ gap: 6, padding: 10, borderRadius: 8, borderWidth: 1, borderColor: theme.border }}>
            <Text style={{ color: theme.foreground, fontWeight: "600", fontSize: 13 }}>
              Where the agent works
            </Text>
            <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
              {(["off", "auto", "this-computer", "private-desktop"] as const).map((choice) => (
                <TargetTile
                  key={choice}
                  theme={theme}
                  choice={choice}
                  selected={status.resolution.requested === choice}
                  disabled={busy}
                  status={status}
                  scope={scope}
                  onPress={() => void chooseTarget(choice)}
                />
              ))}
            </View>
            <Text style={{ color: theme.foregroundMuted, fontSize: 12 }}>
              {status.takeover.paused
                ? "You have control. The agent waits."
                : status.resolution.ready
                  ? "Ready"
                  : "Not ready"}
            </Text>
            {status.resolution.reason ? (
              <Text style={{ color: theme.foregroundMuted, fontSize: 12 }}>
                {status.resolution.reason}
              </Text>
            ) : null}
          </View>

          {status.prerequisites ? (
            <SetupCard
              theme={theme}
              status={status}
              busy={busy}
              onPull={() => void runControl("pull_image")}
              onRecheck={() => void refresh(true)}
            />
          ) : null}

          <View style={{ gap: 6, padding: 10, borderRadius: 8, borderWidth: 1, borderColor: theme.border }}>
            <Text style={{ color: theme.foreground, fontWeight: "600", fontSize: 13 }}>
              This computer
            </Text>
            <Text style={{ color: theme.foregroundMuted, fontSize: 12 }}>
              cua-driver {status.local.version ?? "not installed"} ·{" "}
              {status.local.running ? "Running" : "Stopped"}
            </Text>
            <Text style={{ color: theme.foregroundMuted, fontSize: 12 }}>
              {status.local.permissions.summary}
            </Text>
            <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6 }}>
              <ActionButton
                theme={theme}
                label={
                  status.config.localControlEnabled
                    ? "Local control: On"
                    : "Enable local control"
                }
                active={status.config.localControlEnabled}
                disabled={busy}
                onPress={() =>
                  void updateConfig({
                    localControlEnabled: !status.config.localControlEnabled,
                  })
                }
              />
              <ActionButton
                theme={theme}
                label={status.local.running ? "Stop driver" : "Start driver"}
                disabled={busy || (!status.local.running && !status.config.localControlEnabled)}
                onPress={() =>
                  void runControl(status.local.running ? "stop_local" : "start_local")
                }
              />
              <ActionButton
                theme={theme}
                label={status.takeover.paused ? "Hand back" : "Take control"}
                active={status.takeover.paused}
                disabled={busy}
                onPress={() =>
                  void runControl(
                    status.takeover.paused ? "release_control" : "take_control",
                  )
                }
              />
            </View>
          </View>

          <View style={{ gap: 6, padding: 10, borderRadius: 8, borderWidth: 1, borderColor: theme.border }}>
            <Text style={{ color: theme.foreground, fontWeight: "600", fontSize: 13 }}>
              Its own desktop
            </Text>
            <Text style={{ color: theme.foregroundMuted, fontSize: 12 }}>
              Runtime: {status.privateDesktop.runtime ?? "none"} · State:{" "}
              {status.privateDesktop.state} · Isolation: {status.privateDesktop.isolation}
            </Text>
            <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6 }}>
              <ActionButton
                theme={theme}
                label={
                  status.privateDesktop.state === "running"
                    ? "Stop desktop"
                    : "Start desktop"
                }
                disabled={busy}
                onPress={() =>
                  void runControl(
                    status.privateDesktop.state === "running"
                      ? "stop_private"
                      : "start_private",
                  )
                }
              />
              <ActionButton
                theme={theme}
                label="Reset desktop"
                disabled={busy}
                onPress={() => void runControl("reset_private")}
              />
            </View>
          </View>
        </>
      ) : (
        <View style={{ gap: 8, alignItems: "flex-start" }}>
          {error ? null : (
            <Text style={{ color: theme.foregroundMuted, fontSize: 12 }}>
              {slow ? "The Computer Use plugin has not answered yet." : "Loading"}
            </Text>
          )}
          {error || slow ? (
            <ActionButton theme={theme} label="Try again" onPress={() => void refresh(true)} />
          ) : null}
        </View>
      )}
    </ScrollView>
  );
}
