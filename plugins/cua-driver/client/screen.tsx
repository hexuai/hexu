import { useRpc, type PluginScreenProps } from "@getpaseo/plugin/client";
import { useCallback, useEffect, useMemo, useState } from "react";
import { ScrollView, Text, View } from "react-native";
import {
  controlCua,
  getStatus,
  setConfig,
  setTarget,
  type ControlAction,
  type CuaStatus,
  type CuaTarget,
} from "../shared/contracts";
import { type Scope, TargetTile } from "./live-screen";
import { ActionButton, SetupCard } from "./controls";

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
