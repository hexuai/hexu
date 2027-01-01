export type Provider = "github" | "gitlab";
export type State = "open" | "closed" | "all";
export type Verdict = "comment" | "approve" | "request_changes";

export interface Change {
  number: number;
  title: string;
  author: string;
  url: string;
}

export interface DiffLine {
  index: number;
  text: string;
  old: number | null;
  new: number | null;
}

export interface ReviewFile {
  path: string;
  oldPath: string;
  patch: string;
}

export interface Revision {
  head: string;
  base: string;
  start: string;
  open: boolean;
}
