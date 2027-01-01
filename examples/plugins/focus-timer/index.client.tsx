import { useRpc, useSettings, type PluginClientContext, type PluginSurfaceProps } from "@getpaseo/plugin/client";
import { ComposerPill, SettingsAction, SettingsCard, SettingsInput, useToast } from "@getpaseo/plugin/client/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { Pressable, Text, View } from "react-native";
import { preferences, start, status, stop } from "./shared/contracts";

const queryKey = ["focus-timer", "status"];

function useTimer() {
  const read = useRpc(status);
  return useQuery({ queryKey, queryFn: () => read({}), refetchInterval: 2000 });
}

function timerLabel(phase: "focus" | "break" | null, seconds: number) {
  const minutes = Math.floor(seconds / 60);
  const remainder = seconds % 60;
  return (phase === "break" ? "Break " : "Focus ") + minutes + ":" + (remainder < 10 ? "0" : "") + remainder;
}

function TimerPill({ open }: { open(): void }) {
  const timer = useTimer();
  const toast = useToast();
  const previous = useRef("");
  const state = timer.data?.state ?? "";
  useEffect(() => {
    if (state === "finished" && previous.current === "running") {
      toast.show(timer.data?.phase === "break" ? "Break finished" : "Focus session finished");
    }
    previous.current = state;
  }, [state]);

  let label = "Focus timer";
  if (timer.isError) label = "Timer unavailable";
  else if (state === "running" && timer.data) label = timerLabel(timer.data.phase, timer.data.remainingSeconds);
  else if (state === "finished") label = "Timer finished";
  return <ComposerPill label={label} icon="Timer" onPress={open} />;
}

function TimerPage({ theme }: PluginSurfaceProps) {
  const timer = useTimer();
  const begin = useRpc(start);
  const end = useRpc(stop);
  const cache = useQueryClient();
  const toast = useToast();
  const [busy, setBusy] = useState(false);
  const color = { color: theme.colors.foreground };
  const running = timer.data?.state === "running";
  const change = (phase?: "focus" | "break") => {
    setBusy(true);
    const operation = phase ? begin({ phase }) : end({});
    return operation.then(
      (answer) => {
        cache.setQueryData(queryKey, answer);
        toast.show(phase === "focus" ? "Focus started" : phase === "break" ? "Break started" : "Timer stopped");
      },
      (error: Error) => toast.show(error.message),
    ).finally(() => setBusy(false));
  };

  return <View style={{ padding: 16, gap: 12 }}>
    <Text style={{ ...color, fontWeight: "bold" }}>Focus timer</Text>
    <Text style={color}>{timer.isError ? "Timer unavailable" : running && timer.data
      ? timerLabel(timer.data.phase, timer.data.remainingSeconds)
      : timer.data?.state === "finished" ? "Session finished" : timer.data ? "Ready to start" : "Loading timer"}</Text>
    <Pressable accessibilityRole="button" disabled={busy || running} onPress={() => change("focus")}>
      <Text style={color}>Start focus</Text>
    </Pressable>
    <Pressable accessibilityRole="button" disabled={busy || running} onPress={() => change("break")}>
      <Text style={color}>Start break</Text>
    </Pressable>
    <Pressable accessibilityRole="button" disabled={busy || !running} onPress={() => change()}>
      <Text style={color}>Stop timer</Text>
    </Pressable>
  </View>;
}

function Settings({ theme }: PluginSurfaceProps) {
  const settings = useSettings(preferences);
  const [focus, setFocus] = useState<string | null>(null);
  const [rest, setRest] = useState<string | null>(null);
  const [revision, setRevision] = useState<string | null>(null);
  const color = { color: theme.colors.foreground };
  if (settings.status === "loading") return <Text style={color}>Loading timer settings</Text>;
  if (settings.status !== "ready") return <SettingsAction label={settings.error} actionLabel="Reload" onPress={settings.reload} />;
  const focusText = focus ?? String(settings.values.focusMinutes);
  const breakText = rest ?? String(settings.values.breakMinutes);
  const values = { focusMinutes: Number(focusText), breakMinutes: Number(breakText) };
  const valid = Number.isInteger(values.focusMinutes) && values.focusMinutes >= 1 && values.focusMinutes <= 120
    && Number.isInteger(values.breakMinutes) && values.breakMinutes >= 1 && values.breakMinutes <= 60;
  const edit = (set: (value: string) => void, value: string) => {
    setRevision(revision ?? settings.revision);
    set(value);
  };
  const reset = () => { setFocus(null); setRest(null); setRevision(null); };
  return <View style={{ padding: 16 }}>
    <SettingsCard>
      <SettingsInput label="Focus minutes (1 to 120)" initialValue={focusText} disabled={settings.saving}
        onChangeText={(value) => edit(setFocus, value)} />
      <SettingsInput label="Break minutes (1 to 60)" initialValue={breakText} disabled={settings.saving}
        onChangeText={(value) => edit(setRest, value)} />
      {settings.saveError ? <Text style={color}>{settings.saveError}</Text> : null}
      <SettingsAction label="Use these lengths for new sessions" actionLabel="Save"
        disabled={!valid || revision === null || settings.saving}
        onPress={async () => { if (await settings.save(values, revision ?? settings.revision)) reset(); }} />
      <SettingsAction label="Discard edits and read the current settings" actionLabel="Reload"
        disabled={settings.saving} onPress={() => { reset(); return settings.reload(); }} />
    </SettingsCard>
  </View>;
}

export default function contribute(client: PluginClientContext) {
  const removePage = client.addScreen({ id: "timer", title: "Focus Timer", Component: TimerPage });
  const removePill = client.addComposerPillItem({
    id: "timer", title: "Focus timer", Component: () => <TimerPill open={() => client.openScreen({ screenId: "timer" })} />,
  });
  const removeSettings = client.addSettingsScreen({ id: "timer-settings", title: "Timer settings", icon: "Settings", Component: Settings });
  return () => { removeSettings(); removePill(); removePage(); };
}
