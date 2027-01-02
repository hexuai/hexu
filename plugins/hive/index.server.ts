import type { PluginServerContext } from "@getpaseo/plugin/server";
import {
  hiveRunsGet,
  hiveRunsList,
  managerSummary,
  spydrRunsGet,
  spydrRunsList,
} from "./shared/contracts";
import {
  projectHiveRunGet,
  projectHiveRunsList,
  type PluginRpcCaller,
} from "./server/projection";
import { buildHiveManagerSummary } from "./server/summary";

export interface HiveContributeOptions {
  rpcCaller?: PluginRpcCaller;
  managerPluginIds?: readonly string[];
  timeoutMs?: number;
  staleAfterMs?: number;
  now?: () => Date;
}

/**
 * Independent, optional, strictly read-only Hive daemon plugin.
 *
 * Exposes workspace-scoped Hive run projections and legacy `spydr.*` RPC aliases
 * backed by Manager's existing `spydrList` (`manager.hive.list`) RPC.
 * Holds zero scheduler authority, runs zero background timers, and mutates no state.
 */
export default function contribute(
  server: PluginServerContext,
  options: HiveContributeOptions = {},
) {
  const stopping = new AbortController();

  const makeDeps = (paseo: unknown) => ({
    paseo,
    host: server.host,
    rpcCaller: options.rpcCaller,
    managerPluginIds: options.managerPluginIds,
    timeoutMs: options.timeoutMs,
    staleAfterMs: options.staleAfterMs,
    signal: stopping.signal,
    now: options.now,
  });

  const handleList = (
    input: Parameters<typeof projectHiveRunsList>[1],
    context: { paseo: unknown },
  ) => projectHiveRunsList(makeDeps(context.paseo), input);

  const handleGet = (
    input: Parameters<typeof projectHiveRunGet>[1],
    context: { paseo: unknown },
  ) => projectHiveRunGet(makeDeps(context.paseo), input);

  const disposeList = server.handle(hiveRunsList, handleList);
  const disposeGet = server.handle(hiveRunsGet, handleGet);
  const disposeSpydrList = server.handle(spydrRunsList, handleList);
  const disposeSpydrGet = server.handle(spydrRunsGet, handleGet);
  const disposeSummary = server.handle(managerSummary, (_input, context) =>
    buildHiveManagerSummary(makeDeps(context.paseo)),
  );

  return () => {
    stopping.abort();
    for (const dispose of [
      disposeList,
      disposeGet,
      disposeSpydrList,
      disposeSpydrGet,
      disposeSummary,
    ]) {
      if (typeof dispose === "function") (dispose as () => void)();
    }
  };
}
