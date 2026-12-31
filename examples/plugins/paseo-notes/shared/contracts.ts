import { defineRpc } from "@getpaseo/plugin";
import { z } from "zod";

const output = z.object({ notes: z.array(z.string()) });
export const listNotes = defineRpc({ name: "notes.list", input: z.object({}), output });
export const addNote = defineRpc({ name: "notes.add", input: z.object({ text: z.string().min(1).max(1000) }), output });
export const clearNotes = defineRpc({ name: "notes.clear", input: z.object({}), output });
