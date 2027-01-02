import { useState } from "react";
import { ScrollView, Text, View } from "react-native";
import { useMutation, useQuery } from "@tanstack/react-query";
import { useRpc, useSettings, type PluginClientContext, type PluginSidebarItemProps, type PluginSurfaceProps, type SettingsState } from "@getpaseo/plugin/client";
import { SettingsAction, SettingsCard, SettingsInput, SettingsSection, SettingsSwitch, SidebarRow } from "@getpaseo/plugin/client/ui";
import { list, settings, stop, customArgs as zodCustomArgs, type Settings } from "./shared/contracts";

type Ready = Extract<SettingsState<typeof settings.schema>, { status: "ready" }>;

function Controls({ state }: { state: Ready }) {
  const [draft, setDraft] = useState({
    ...state.values,
    dapTimeout: String(state.values.dapTimeout),
    kernelTimeout: String(state.values.kernelTimeout),
  });
  const [argumentError, setArgumentError] = useState<string | null>(null);
  function field(key: keyof typeof draft, label: string) {
    return <SettingsInput
      key={key}
      label={label}
      initialValue={String(draft[key])}
      error={key === "customArgs" ? argumentError : undefined}
      onChangeText={(value) => setDraft((previous) => ({ ...previous, [key]: value }))}
      disabled={state.saving}
    />;
  }
  function toggle(key: "dapEnabled" | "kernelEnabled", value: boolean) {
    void state.save({ ...state.values, [key]: value }, state.revision);
  }
  function save() {
    try {
      zodCustomArgs.parse(draft.customArgs);
      setArgumentError(null);
    } catch {
      setArgumentError('Enter a JSON array of arguments, for example ["--flag", "value"].');
      return;
    }
    const values: Settings = {
      ...draft,
      dapEnabled: state.values.dapEnabled,
      kernelEnabled: state.values.kernelEnabled,
      dapTimeout: Number(draft.dapTimeout),
      kernelTimeout: Number(draft.kernelTimeout),
    };
    return state.save(values, state.revision);
  }

  return (
    <>
      <SettingsSection title="Enable execution">
        <SettingsCard>
          <SettingsSwitch label="DAP Debugger" value={state.values.dapEnabled}
            disabled={state.saving} onValueChange={(value) => toggle("dapEnabled", value)} />
          <SettingsSwitch label="Persistent Eval Kernel" value={state.values.kernelEnabled}
            disabled={state.saving} onValueChange={(value) => toggle("kernelEnabled", value)} />
        </SettingsCard>
      </SettingsSection>
      <SettingsSection title="Debug adapters">
        <SettingsCard>
          {field("lldbPath", "LLDB adapter")}
          {field("debugpyPath", "debugpy adapter")}
          {field("dlvPath", "Delve executable")}
          {field("customAdapter", "Custom adapter")}
          {field("customArgs", "Custom arguments (JSON array)")}
          {field("dapTimeout", "DAP timeout (ms)")}
        </SettingsCard>
      </SettingsSection>
      <SettingsSection title="Eval runtimes">
        <SettingsCard>
          {field("pythonPath", "Python executable")}
          {field("bunPath", "Bun executable")}
          {field("kernelTimeout", "Maximum eval time (ms)")}
          <SettingsAction label="Execution settings" actionLabel="Save"
            disabled={state.saving} onPress={async () => { await save(); }} />
        </SettingsCard>
      </SettingsSection>
    </>
  );
}

function DevTools({ host, layout, theme }: PluginSurfaceProps) {
  const settingsState = useSettings(settings);
  const fetchStatus = useRpc(list);
  const stopWorker = useRpc(stop);
  const status = useQuery({ queryKey: ["devtools", host.id, "workers"], queryFn: () => fetchStatus({}), refetchInterval: 2000 });
  const terminate = useMutation({
    mutationFn: (id: string) => stopWorker({ id }),
    onSuccess: async () => { await status.refetch(); },
  });
  const muted = { color: theme.colors.foregroundMuted, padding: 12 };
  const error = { color: theme.colors.statusDanger, padding: 12 };

  return (
    <ScrollView style={{ flex: 1, backgroundColor: theme.colors.surface0 }}
      contentContainerStyle={{ padding: 20, gap: 16 }}>
      <Text style={{ color: theme.colors.foreground, fontSize: 22, fontWeight: "600" }}>DevTools</Text>
      <Text style={{ color: theme.colors.foregroundMuted }}>
        Debug adapters and eval cells run locally with access to the host.
      </Text>
      <View style={{ flexDirection: layout.compact ? "column" : "row", gap: 16 }}>
        <View style={{ flex: 1, gap: 16 }}>
          {settingsState.status === "ready"
            ? <Controls key={settingsState.revision} state={settingsState} />
            : <Text style={muted}>{settingsState.status === "loading" ? "Loading settings…" : settingsState.error}</Text>}
          {settingsState.status === "ready" && settingsState.saveError
            ? <Text style={error}>{settingsState.saveError}</Text> : null}
        </View>
        <View style={{ flex: 1, gap: 16 }}>
          <SettingsSection title="Active debug sessions and kernels">
            <SettingsCard>
              {status.isError ? <Text style={error}>{String(status.error)}</Text>
                : !status.data ? <Text style={muted}>Loading processes…</Text>
                : status.data.workers.length === 0 ? <Text style={muted}>No active processes.</Text>
                : status.data.workers.map((worker) => (
                    <SettingsAction key={worker.id} label={worker.label + " · " + worker.state}
                      hint={"Agent " + worker.owner}
                      actionLabel={worker.kind === "dap" ? "Terminate" : "Reset"}
                      disabled={terminate.isPending || worker.state === "stopping"}
                      onPress={() => terminate.mutate(worker.id)} />
                  ))}
              {terminate.isError ? <Text style={error}>{String(terminate.error)}</Text> : null}
            </SettingsCard>
          </SettingsSection>
          <SettingsSection title="Recent activity">
            <SettingsCard>
              {status.data && status.data.activity.length === 0 ? <Text style={muted}>No activity yet.</Text> : null}
              {status.data?.activity.map((item) => (
                <View key={item.id} style={{ paddingHorizontal: 12, paddingVertical: 6 }}>
                  <Text style={{ color: theme.colors.foreground }}>{item.label + " · " + item.outcome}</Text>
                  <Text style={{ color: theme.colors.foregroundMuted }}>{new Date(item.at).toLocaleTimeString()}</Text>
                </View>
              ))}
            </SettingsCard>
          </SettingsSection>
        </View>
      </View>
    </ScrollView>
  );
}

function DevToolsItem({ currentScreen, openScreen }: PluginSidebarItemProps) {
  return <SidebarRow icon="Terminal" active={currentScreen?.screenId === "devtools"}
    onPress={() => openScreen({ screenId: "devtools" })} />;
}

export default function contribute(client: PluginClientContext) {
  const screen = client.addScreen({ id: "devtools", title: "DevTools", Component: DevTools });
  const sidebar = client.addSidebarHeaderItem({ id: "devtools", title: "DevTools", Component: DevToolsItem });
  return () => { sidebar(); screen(); };
}
