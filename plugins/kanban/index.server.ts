import { defineRpc } from "@getpaseo/plugin";
import { defineAgentTool, type PluginServerContext } from "@getpaseo/plugin/server";
import { randomUUID } from "node:crypto";
import { z } from "zod";
import { workspaces } from "./shared/rpc";
import { statuses, total, type Card } from "./shared/model";
import { BoardStore } from "./server/store";

const id = z.string().regex(/^[a-zA-Z0-9_-]{1,128}$/);
const title = z.string().trim().min(1).max(200);
const text = z.string().trim().min(1).max(16000);
const status = z.enum(statuses);
const count = z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER);
const tags = z.array(title).max(30);
const cardRef = z.object({ id, revision: count });
const scope = z.object({ workspaceId: id, actor: title.optional() });
const output = z.record(z.string(), z.unknown());

export default function contribute(server: PluginServerContext) {
  server.handle(workspaces, async ({ query }, ctx) => {
    const result = await ctx.paseo.workspaces.list({
      filter: query ? { query } : undefined,
      page: { limit: 20 },
    });
    return { workspaces: result.entries.map(({ id, name }) => ({ id, name })) };
  });
  const store = new BoardStore(server.dataDir);
  function action<S extends z.ZodRawShape>(
    name: string, description: string, schema: z.ZodObject<S>,
    run: (workspaceId: string, args: z.output<z.ZodObject<S>>, actor?: string) => object,
  ) {
    const input = schema.extend(scope.shape).strict();
    server.handle(defineRpc({ name, input, output }), async (args, ctx) => {
      const { workspaceId, actor } = scope.parse(args);
      const selected = await ctx.paseo.workspaces.ref(workspaceId).refresh();
      if (selected?.id !== workspaceId || selected.archivingAt) throw new Error("Workspace unavailable.");
      return { ...run(workspaceId, args as z.output<z.ZodObject<S>>, actor) };
    });
    return (workspaceId: string, actor: string) => defineAgentTool({
      name, description, input: schema.strict(),
      async execute(args) {
        try {
          const result = { ...run(id.parse(workspaceId), args, actor) };
          return { text: JSON.stringify(result), structuredContent: result };
        } catch (error) {
          return { text: String(error), isError: true };
        }
      },
    });
  }

  function edit<S extends z.ZodRawShape>(
    name: string, description: string, fields: S,
    apply: (card: Card, args: z.output<z.ZodObject<S>>, cards: Card[], actor: string) => void,
  ) {
    return action(name, description, cardRef.extend(fields), (workspaceId, args, actor) =>
      store.change(workspaceId, (board) => {
        const ref = cardRef.parse(args);
        const card = board.cards.find((item) => item.id === ref.id);
        if (!card) throw new Error("Card not found.");
        if (card.revision !== ref.revision) throw new Error("Card changed. Refresh before retrying.");
        apply(card, args as z.output<z.ZodObject<S>>, board.cards, actor ?? "Workspace user");
        card.revision++;
        return card;
      }));
  }

  const tools = [
    action("kanban_list", "List cards, revisions, and board costs.", z.object({
      status: status.optional(), assignee: title.optional(), tag: title.optional(),
    }), (workspaceId, args) => {
      const board = store.read(workspaceId);
      const cards = board.cards.filter((card) =>
        (!args.status || card.status === args.status) &&
        (!args.assignee || card.assignee === args.assignee) &&
        (!args.tag || card.tags.includes(args.tag)));
      return {
        revision: board.revision,
        cards,
        cardTotals: cards.map((card) => ({ id: card.id, ...total([card]) })),
        total: total(board.cards),
      };
    }),
    action("kanban_add", "Add a backlog card.", z.object({
      title, description: text.optional(), tags: tags.optional(),
    }), (workspaceId, args) => store.change(workspaceId, (board) => {
      const card: Card = {
        id: randomUUID(), revision: 1, title: args.title, description: args.description ?? "",
        status: "backlog", assignee: null, tags: args.tags ?? [], dependencies: [], subtasks: [], log: [], costs: [],
      };
      board.cards.push(card);
      return card;
    })),
    edit("kanban_claim", "Claim an unassigned backlog card at its current revision.", {}, (card, _, cards, actor) => {
      if (card.assignee || card.status !== "backlog") throw new Error("Card is already claimed or outside Backlog.");
      if (card.dependencies.some((id) => cards.find((item) => item.id === id)?.status !== "done")) {
        throw new Error("Complete dependencies before claiming.");
      }
      card.assignee = actor;
      card.status = "in_progress";
    }),
    edit("kanban_move", "Move a card. Backlog releases its claim.", { status }, (card, args, _, actor) => {
      if (card.assignee && card.assignee !== actor) throw new Error("Only the assignee may move this card.");
      if (args.status === "in_progress" && !card.assignee) throw new Error("Claim the card to start work.");
      card.status = args.status;
      if (args.status === "backlog") card.assignee = null;
    }),
    edit("kanban_update", "Update card details.", {
      title: title.optional(), description: z.string().max(16000).optional(), tags: tags.optional(),
    }, (card, args) => {
      if (args.title !== undefined) card.title = args.title;
      if (args.description !== undefined) card.description = args.description;
      if (args.tags !== undefined) card.tags = args.tags;
    }),
    edit("kanban_subtask", "Add a subtask or set its completion by zero-based index.", {
      task: title.optional(), index: count.optional(), done: z.boolean().optional(),
    }, (card, args) => {
      if (args.task && args.index === undefined && args.done === undefined) {
        card.subtasks.push({ title: args.task, done: false });
        return;
      }
      const task = args.index === undefined ? undefined : card.subtasks[args.index];
      if (!task || args.done === undefined || args.task) throw new Error("Supply a task, or an index and completion.");
      task.done = args.done;
    }),
    edit("kanban_depend", "Add or remove a dependency.", { dependency: id, remove: z.boolean().optional() },
      (card, args, cards) => {
        if (args.remove) {
          card.dependencies = card.dependencies.filter((id) => id !== args.dependency);
          return;
        }
        const byId = new Map(cards.map((item) => [item.id, item]));
        if (!byId.has(args.dependency)) throw new Error("Dependency not found.");
        const pending = [args.dependency];
        const seen = new Set<string>();
        while (pending.length) {
          const next = pending.pop()!;
          if (next === card.id) throw new Error("Dependency would create a cycle.");
          if (seen.has(next)) continue;
          seen.add(next);
          pending.push(...(byId.get(next)?.dependencies ?? []));
        }
        if (!card.dependencies.includes(args.dependency)) card.dependencies.push(args.dependency);
      }),
    edit("kanban_log", "Append a work note.", { text }, (card, args, _, actor) => {
      card.log.push({ actor, text: args.text, at: new Date().toISOString() });
    }),
    edit("kanban_cost", "Record attributed tokens and millionths of a dollar with a unique entry key.", {
      key: id, tokens: count, micros: count,
    }, (card, args, _, actor) => {
      if (card.costs.some((cost) => cost.key === args.key)) throw new Error("Cost entry already recorded.");
      card.costs.push({ actor, key: args.key, tokens: args.tokens, micros: args.micros });
    }),
    edit("kanban_delete", "Delete a card with no dependents.", { confirm: z.literal(true) }, (card, _, cards, actor) => {
      if (card.assignee && card.assignee !== actor) throw new Error("Only the assignee may delete this card.");
      if (cards.some((item) => item.dependencies.includes(card.id))) throw new Error("Remove incoming dependencies first.");
      cards.splice(cards.indexOf(card), 1);
    }),
  ];

  return server.addHook("agent.open.before", async ({ request }) => {
    const workspaceId = request.workspaceId;
    if (!workspaceId || request.purpose !== "interactive" || !request.capabilities.tools) return;
    const existing = new Set(request.tools.map((tool) => tool.name));
    return {
      ...request,
      tools: [...request.tools, ...tools.map((make) => make(workspaceId, request.agentId)).filter((tool) => !existing.has(tool.name) && !request.capabilities.disabledTools.includes(tool.name))],
    };
  });
}
