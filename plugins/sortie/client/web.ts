import { Platform, type View } from "react-native";

type WebElement = {
  focus(options: { preventScroll: boolean }): void;
  setAttribute(name: string, value: string): void;
};

/** The browser element behind a ref. Null on phones, and in TurboPaseo's native client, which has no refs. */
function element(target: View | null | undefined) {
  return Platform.OS === "web" && target
    ? (target as unknown as WebElement)
    : null;
}

export function focusElement(target: View | null | undefined) {
  element(target)?.focus({ preventScroll: true });
}

/** React Native's web Pressable drops `aria-disabled`, and its `disabled` prop gives up keyboard focus. */
export function markDisabled(target: View | null, disabled: boolean) {
  element(target)?.setAttribute("aria-disabled", String(disabled));
}
