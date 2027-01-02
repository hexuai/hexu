declare module "@getpaseo/plugin/client" {
  export function useAgent(id: string): { id: string; title?: string | null } | undefined;
}

declare module "react-native" {
  import type { Node } from "hexu/plugin";
  export function useWindowDimensions(): { width: number };
  export function Pressable(props: {
    children: Node;
    disabled?: boolean;
    accessibilityLabel?: string;
    onPress: () => unknown;
    style?: Record<string, string | number | undefined>;
  }): JSX.Element;
}
