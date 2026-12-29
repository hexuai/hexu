import { useRpc, type PluginScreenProps } from "@getpaseo/plugin/client";
import { useCallback, useEffect, useState } from "react";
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
  type PreviewResult,
} from "../shared/contracts";

type Theme = PluginScreenProps["theme"];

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
        backgroundColor: active ? theme.accent : theme.surface,
        opacity: disabled ? 0.5 : 1,
      }}
    >
      <Text
        style={{
          color: active ? theme.background : theme.foreground,
          fontSize: 12,
          fontWeight: "600",
        }}
      >
        {label}
      </Text>
    </Pressable>
  );
}

export function CuaScreen({ theme, params }: PluginScreenProps) {
  const workspaceId =
    typeof params?.workspaceId === "string" ? params.workspaceId : undefined;
  const agentId =
    typeof params?.agentId === "string" ? params.agentId : undefined;

  const callStatus = useRpc(getStatus);
  const callSetTarget = useRpc(setTarget);
  const callSetConfig = useRpc(setConfig);
  const callControl = useRpc(controlCua);
  const callPreview = useRpc(capturePreview);

  const [status, setStatus] = useState<CuaStatus | null>(null);
  const [preview, setPreview] = useState<PreviewResult | null>(null);
  const [busy, setBusy] = useState(false);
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
        setError(err instanceof Error ? err.message : "Failed to load CUA status.");
      } finally {
        setBusy(false);
      }
    },
    [callStatus, workspaceId, agentId],
  );

  useEffect(() => {
    void refresh(false);
  }, [refresh]);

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

  const loadPreview = async () => {
    setBusy(true);
    setError(null);
    try {
      const res = await callPreview({ workspaceId, agentId });
      setPreview(res);
      if (!res.ok && res.error) setError(res.error);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Preview capture failed.");
    } finally {
      setBusy(false);
    }
  };

  return (
    <ScrollView
      style={{ flex: 1, backgroundColor: theme.background }}
      contentContainerStyle={{ padding: 12, gap: 12 }}
    >
      <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
        <Text style={{ color: theme.foreground, fontSize: 16, fontWeight: "700" }}>
          Computer use (CUA)
        </Text>
        <ActionButton
          theme={theme}
          label="Refresh"
          disabled={busy}
          onPress={() => void refresh(true)}
        />
      </View>

      {error ? (
        <Text style={{ color: theme.danger ?? "#d9534f", fontSize: 12 }}>{error}</Text>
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
            <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6 }}>
              {(["off", "auto", "this-computer", "private-desktop"] as const).map((choice) => (
                <ActionButton
                  key={choice}
                  theme={theme}
                  label={targetLabels[choice]}
                  active={status.resolution.requested === choice}
                  disabled={busy}
                  onPress={() => void chooseTarget(choice)}
                />
              ))}
            </View>
            <Text style={{ color: theme.foregroundMuted, fontSize: 12 }}>
              Active: {status.resolution.effective} ({status.resolution.ready ? "ready" : "not ready"})
            </Text>
            {status.resolution.reason ? (
              <Text style={{ color: theme.foregroundMuted, fontSize: 12 }}>
                {status.resolution.reason}
              </Text>
            ) : null}
          </View>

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

          <View style={{ gap: 6, padding: 10, borderRadius: 8, borderWidth: 1, borderColor: theme.border }}>
            <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
              <Text style={{ color: theme.foreground, fontWeight: "600", fontSize: 13 }}>
                Screen preview
              </Text>
              <ActionButton
                theme={theme}
                label="Capture preview"
                disabled={busy}
                onPress={() => void loadPreview()}
              />
            </View>
            {preview?.ok && preview.base64 ? (
              <Image
                source={{ uri: `data:${preview.mime ?? "image/png"};base64,${preview.base64}` }}
                style={{ width: "100%", height: 180, borderRadius: 6 }}
                resizeMode="contain"
              />
            ) : (
              <Text style={{ color: theme.foregroundMuted, fontSize: 12 }}>
                Capture a preview on demand to inspect the active screen.
              </Text>
            )}
          </View>
        </>
      ) : (
        <Text style={{ color: theme.foregroundMuted, fontSize: 12 }}>Loading CUA status...</Text>
      )}
    </ScrollView>
  );
}
