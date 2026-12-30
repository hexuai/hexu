import type { PluginScreenProps } from "@getpaseo/plugin/client";
import { Icon } from "@getpaseo/plugin/client/ui";
import { useEffect, useRef, type ReactNode } from "react";
import { AccessibilityInfo, Platform, Pressable, ScrollView, Text, View } from "react-native";
import { focusElement, markDisabled } from "./web";

// TurboPaseo's native client has its own ScrollView, which cannot scroll sideways, and no refs.
export const inTurboPaseo =
  (ScrollView as { __primitive?: boolean }).__primitive === true;

/** Height of buttons and fields. Phones need room for a finger. */
export const controlHeight = Platform.OS === "web" ? 36 : 44;

export type Theme = PluginScreenProps["theme"];
type ButtonKind = "primary" | "secondary" | "danger";

/** Moves keyboard or screen reader focus. TurboPaseo's native client has no refs, so it does nothing there. */
export function focusOn(target: View | null | undefined) {
  if (!target) return;
  if (Platform.OS === "web") focusElement(target);
  else AccessibilityInfo.sendAccessibilityEvent(target, "focus");
}

/** iOS has no live regions. */
export function useAnnouncement(message: string) {
  useEffect(() => {
    if (message && Platform.OS === "ios")
      AccessibilityInfo.announceForAccessibility(message);
  }, [message]);
}

export function small(theme: Theme) {
  return theme.fontSize?.sm ?? 13;
}

export function Button({
  theme,
  title,
  icon,
  kind = "secondary",
  onPress,
  disabled = false,
  expanded,
  selected,
}: {
  theme: Theme;
  title: string;
  icon?: string;
  kind?: ButtonKind;
  onPress: () => void;
  disabled?: boolean;
  expanded?: boolean;
  selected?: boolean;
}) {
  const button = useRef<View>(null);
  useEffect(() => markDisabled(button.current, disabled), [disabled]);
  const { colors } = theme;
  const primary = kind === "primary";
  const ink = primary
    ? colors.accentForeground
    : kind === "danger"
    ? colors.statusDanger
    : colors.foreground;
  return (
    <Pressable
      ref={button}
      accessibilityRole="button"
      // A browser drops keyboard focus from a button that gets the `disabled` prop.
      disabled={inTurboPaseo && disabled}
      aria-disabled={disabled}
      aria-expanded={expanded}
      aria-pressed={selected}
      onPress={() => {
        if (!disabled) onPress();
      }}
      style={({ pressed }) => ({
        flexDirection: "row",
        alignItems: "center",
        justifyContent: "center",
        gap: 6,
        minHeight: controlHeight,
        paddingHorizontal: 12,
        backgroundColor: primary
          ? colors.accent
          : pressed || selected
          ? colors.surface2
          : colors.surface1,
        borderColor: primary || selected ? colors.accent : colors.border,
        borderWidth: 1,
        borderRadius: 6,
        opacity: disabled ? 0.5 : pressed && primary ? 0.85 : 1,
      })}
    >
      {icon ? <Icon name={icon} size={14} color={ink} /> : null}
      <Text style={{ color: ink, fontSize: small(theme), fontWeight: "500" }}>
        {title}
      </Text>
    </Pressable>
  );
}

export function IconButton({
  theme,
  icon,
  label,
  onPress,
  disabled = false,
}: {
  theme: Theme;
  icon: string;
  label: string;
  onPress: () => void;
  disabled?: boolean;
}) {
  const button = useRef<View>(null);
  useEffect(() => markDisabled(button.current, disabled), [disabled]);
  return (
    <Pressable
      ref={button}
      accessibilityRole="button"
      accessibilityLabel={label}
      disabled={inTurboPaseo && disabled}
      aria-disabled={disabled}
      onPress={() => {
        if (!disabled) onPress();
      }}
      style={({ pressed }) => ({
        width: controlHeight,
        height: controlHeight,
        alignItems: "center",
        justifyContent: "center",
        borderRadius: 6,
        backgroundColor:
          pressed && !disabled ? theme.colors.surface2 : "transparent",
        opacity: disabled ? 0.5 : 1,
      })}
    >
      <Icon name={icon} size={16} color={theme.colors.foregroundMuted} />
    </Pressable>
  );
}

export function SectionTitle({ theme, children }: { theme: Theme; children: string }) {
  return (
    <Text
      accessibilityRole="header"
      style={{
        color: theme.colors.foregroundMuted,
        fontSize: small(theme),
        fontWeight: "600",
      }}
    >
      {children}
    </Text>
  );
}

export function Note({ theme, children }: { theme: Theme; children: ReactNode }) {
  return (
    <Text
      style={{ color: theme.colors.foregroundMuted, fontSize: small(theme) }}
    >
      {children}
    </Text>
  );
}

/**
 * A bordered group of rows with a line between them. The rows are not `children`, because
 * TurboPaseo's native client passes a single child without its array.
 */
export function RowGroup({ theme, rows }: { theme: Theme; rows: ReactNode[] }) {
  return (
    <View
      style={{
        borderWidth: 1,
        borderColor: theme.colors.border,
        borderRadius: 8,
        overflow: "hidden",
      }}
    >
      {rows.map((row, index) => (
        <View key={index}>
          {index > 0 ? (
            <View style={{ height: 1, backgroundColor: theme.colors.border }} />
          ) : null}
          {row}
        </View>
      ))}
    </View>
  );
}

export function Fact({
  theme,
  label,
  value,
  children,
}: {
  theme: Theme;
  label: string;
  value: string;
  children?: ReactNode;
}) {
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        gap: 8,
        minHeight: 34,
        paddingHorizontal: 12,
        paddingVertical: 4,
      }}
    >
      <View style={{ width: 84 }}>
        <Note theme={theme}>{label}</Note>
      </View>
      <View style={{ flex: 1 }}>
        <Text
          selectable
          style={{ color: theme.colors.foreground, fontSize: small(theme) }}
        >
          {value}
        </Text>
      </View>
      {children}
    </View>
  );
}

export function EmptyState({
  theme,
  icon,
  title,
  detail,
}: {
  theme: Theme;
  icon: string;
  title: string;
  detail: string;
}) {
  return (
    <View
      style={{
        alignItems: "center",
        gap: 10,
        padding: 24,
        borderRadius: 10,
        backgroundColor: theme.colors.surface1,
      }}
    >
      <Icon name={icon} size={28} color={theme.colors.accent} />
      <Text style={{ color: theme.colors.foreground, fontWeight: "600" }}>
        {title}
      </Text>
      <Text
        style={{
          color: theme.colors.foregroundMuted,
          fontSize: small(theme),
          textAlign: "center",
        }}
      >
        {detail}
      </Text>
    </View>
  );
}
