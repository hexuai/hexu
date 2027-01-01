import type { PluginServerContext } from "@getpaseo/plugin/server";
import { preferences, start, status, stop } from "./shared/contracts";

export default function contribute(server: PluginServerContext) {
  const settings = server.registerSettings(preferences);
  let timer: { phase: "focus" | "break"; endsAt: number } | null = null;

  const snapshot = () => {
    const remainingSeconds = timer ? Math.max(0, Math.ceil((timer.endsAt - Date.now()) / 1000)) : 0;
    const state = timer === null ? "idle" as const : remainingSeconds ? "running" as const : "finished" as const;
    return { phase: timer?.phase ?? null, state, remainingSeconds };
  };

  server.handle(status, snapshot);
  server.handle(start, async ({ phase }) => {
    const configuration = await settings.read();
    if (configuration.status !== "ready") throw new Error("Fix the timer settings before starting.");
    if (snapshot().state === "running") throw new Error("Stop the current timer before starting another.");
    const minutes = phase === "focus" ? configuration.values.focusMinutes : configuration.values.breakMinutes;
    timer = { phase, endsAt: Date.now() + minutes * 60_000 };
    return snapshot();
  });
  server.handle(stop, () => {
    timer = null;
    return snapshot();
  });
  return () => {};
}
