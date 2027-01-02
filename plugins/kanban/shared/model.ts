export const statuses = ["backlog", "in_progress", "review", "done"] as const;
export type Status = typeof statuses[number];
export interface Cost { actor: string; tokens: number; micros: number; key: string }
export interface Card {
  id: string;
  revision: number;
  title: string;
  description: string;
  status: Status;
  assignee: string | null;
  tags: string[];
  dependencies: string[];
  subtasks: { title: string; done: boolean }[];
  log: { actor: string; text: string; at: string }[];
  costs: Cost[];
}
export function total(cards: Card[]) {
  let tokens = 0;
  let micros = 0;
  for (const card of cards) for (const cost of card.costs) {
    tokens += cost.tokens;
    micros += cost.micros;
  }
  return { tokens, micros };
}
