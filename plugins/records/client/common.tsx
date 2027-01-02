import { defineRpc } from "@getpaseo/plugin";
import { useRpc } from "@getpaseo/plugin/client";
import { useEffect, useState } from "react";
import { Pressable, Text, View } from "react-native";
import { z } from "zod";
import { workspaces } from "../shared/rpc";

export function useCall<T>(name: string) {
  return useRpc(defineRpc({ name, input: z.record(z.string(), z.unknown()), output: z.custom<T>() }));
}

export function Button({ label, onPress, selected, disabled }: {
  label: string; onPress: () => void; selected?: boolean; disabled?: boolean;
}) {
  return <Pressable accessibilityRole="button" accessibilityState={{ selected, disabled }}
    disabled={disabled} onPress={onPress}
    style={{ paddingVertical: 6, paddingHorizontal: 9, borderRadius: 6, borderWidth: selected ? 2 : 1, opacity: disabled ? 0.5 : 1 }}>
    <Text style={{ fontWeight: selected ? "bold" : "normal" }}>{label}</Text>
  </Pressable>;
}

export function WorkspacePicker({ value, choose }: { value: string; choose: (id: string) => void }) {
  const list = useRpc(workspaces);
  const [choices, setChoices] = useState<{ id: string; name: string }[]>([]);
  const [expanded, setExpanded] = useState(false);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(true);
  useEffect(() => {
    let active = true;
    void list({}).then((result) => {
      if (!active) return;
      setChoices(result.workspaces);
      if (!value && result.workspaces.length) choose(result.workspaces[0].id);
      setLoading(false);
    }).catch((failure) => {
      if (!active) return;
      setError(String(failure));
      setLoading(false);
    });
    return () => { active = false; };
  }, []);
  const selected = choices.find((item) => item.id === value);
  return <View style={{ gap: 6 }}>
    {error ? <Text accessibilityRole="alert">{error}</Text> : null}
    {loading ? <Text>Loading workspaces…</Text> : null}
    {!loading && !choices.length && !error ? <Text>No active workspaces.</Text> : null}
    {choices.length ? <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6 }}>
      <Button label={"Workspace: " + (selected?.name ?? "Choose")} onPress={() => setExpanded(!expanded)} selected={expanded} />
      {expanded ? choices.map((item) => <Button key={item.id} label={item.name} selected={item.id === value} onPress={() => {
        choose(item.id);
        setExpanded(false);
      }} />) : null}
    </View> : null}
  </View>;
}
