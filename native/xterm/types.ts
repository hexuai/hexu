// Public xterm types for the native build: upstream's typings, but `Terminal` is the class that
// implements it, because the serialize addon reads options that the headless typings leave out.
import type { Terminal } from "./upstream/src/headless/public/Terminal";

export type * from "./upstream/typings/xterm-headless";
export type { Terminal };

export interface ITerminalAddon {
  activate(terminal: Terminal): void;
  dispose(): void;
}
