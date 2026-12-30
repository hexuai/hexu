import { useRpc } from "@getpaseo/plugin/client";
import { useEffect, useState } from "react";
import { Image, Pressable, Text, View } from "react-native";
import { capturePreview, type CuaStatus, type CuaTarget } from "../shared/contracts";
import { type Theme, targetLabels } from "./controls";

export interface Scope {
  workspaceId?: string;
  agentId?: string;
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

export function TargetTile({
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
