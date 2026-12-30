import type { PluginScreenProps } from "@getpaseo/plugin/client";
import { Pressable, Text, View } from "react-native";
import type { CuaStatus, CuaTarget } from "../shared/contracts";

export type Theme = PluginScreenProps["theme"]["colors"];

export const targetLabels: Record<CuaTarget, string> = {
  off: "Off",
  auto: "Let it choose",
  "this-computer": "This computer",
  "private-desktop": "Its own desktop",
};

export function ActionButton({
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

const prerequisiteMarks = { ok: "✓", warning: "!", missing: "✕", blocked: "–" } as const;
const prerequisiteStates = {
  ok: "Ready",
  warning: "Needs attention",
  missing: "Missing",
  blocked: "Waiting",
} as const;

export function SetupCard({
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
