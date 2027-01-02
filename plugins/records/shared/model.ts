export const stores = ["adrs", "rfcs", "prds", "reports"] as const;
export type Store = typeof stores[number];
export const recordPath = /^(?:[a-zA-Z0-9][a-zA-Z0-9_.-]*\/)*[a-zA-Z0-9][a-zA-Z0-9_.-]*\.md$/;

export const statuses: Record<Store, string[]> = {
  adrs: ["proposed", "accepted", "deprecated", "superseded"],
  rfcs: ["draft", "open", "accepted", "rejected", "withdrawn", "implemented"],
  prds: ["draft", "planned", "in progress", "shipped", "deferred", "cancelled"],
  reports: ["open", "investigating", "resolved", "closed"],
};

export interface Summary {
  store: Store;
  id: number | null;
  file: string;
  title: string;
  status: string;
  revision: string;
}
export interface Entry extends Summary { markdown: string; missing: string[] }
