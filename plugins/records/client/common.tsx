import { defineRpc } from "@getpaseo/plugin";
import { useRpc } from "@getpaseo/plugin/client";
import { useEffect, useState } from "react";
import { Pressable, Text, TextInput, View } from "react-native";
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
  const [query, setQuery] = useState("");
  const [label, setLabel] = useState("");
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(true);
  useEffect(() => {
    let active = true;
    setLoading(true);
    setError("");
    void list({ query: query.trim() || undefined }).then((result) => {
      if (!active) return;
      setChoices(result.workspaces);
      if (!value && !query && result.workspaces.length) {
        setLabel(result.workspaces[0].name);
        choose(result.workspaces[0].id);
      }
      const current = result.workspaces.find((item) => item.id === value);
      if (current) setLabel(current.name);
      setLoading(false);
    }).catch((failure) => {
      if (!active) return;
      setError(String(failure));
      setLoading(false);
    });
    return () => { active = false; };
  }, [query]);
  return <View style={{ gap: 6 }}>
    {error ? <Text accessibilityRole="alert">{error}</Text> : null}
    {loading ? <Text>Loading workspaces…</Text> : null}
    <View style={{ flexDirection: "row", gap: 6 }}>
      <Button label={"Workspace: " + (label || "Choose")} onPress={() => setExpanded(!expanded)} selected={expanded} />
    </View>
    {expanded ? <View style={{ gap: 6 }}>
      <TextInput accessibilityLabel="Find workspace" placeholder="Find workspace" value={query} maxLength={120}
        onChangeText={setQuery} style={{ borderWidth: 1, borderRadius: 6, padding: 7 }} />
      {!loading && !choices.length && !error ? <Text>No matching workspaces.</Text> : null}
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6 }}>
        {choices.map((item) => <Button key={item.id} label={item.name} selected={item.id === value} disabled={loading} onPress={() => {
          setLabel(item.name);
          choose(item.id);
          setExpanded(false);
        }} />)}
      </View>
    </View> : null}
  </View>;
}
