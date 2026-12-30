import { Icon } from "@getpaseo/plugin/client/ui";
import { useState } from "react";
import { Text, View } from "react-native";
import type { Failure } from "../shared/contracts";
import { type Theme, useAnnouncement, Button } from "./controls";

export function unreachable(error: unknown): Failure {
  return {
    summary: "Could not get an answer from the selected Paseo host.",
    details: error instanceof Error ? error.message : "",
  };
}

export function FailureNotice({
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
        backgroundColor: theme.colors.surface1,
        borderRadius: 8,
      }}
    >
      <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
        <Icon
          name="TriangleAlert"
          size={16}
          color={theme.colors.statusWarning}
        />
        <Text accessibilityRole="alert" style={{ color, flex: 1, fontWeight: "600" }}>
          {failure.summary}
        </Text>
      </View>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
        {onRetry ? (
          <Button
            theme={theme}
            title="Retry"
            icon="RefreshCw"
            onPress={onRetry}
          />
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
