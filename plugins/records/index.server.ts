import { defineRpc } from "@getpaseo/plugin";
import { defineAgentTool, type PluginServerContext } from "@getpaseo/plugin/server";
import { z } from "zod";
import { workspaces } from "./shared/rpc";
import { recordPath, stores } from "./shared/model";
import { RecordStore } from "./server/store";

const scope = z.object({ workspaceId: z.string().regex(/^[a-zA-Z0-9_-]{1,128}$/) });
const store = z.enum(stores);
const number = z.number().int().positive().max(999999999);
const file = z.string().regex(recordPath).max(1024);
const selector = z.union([number, file]);
const slug = z.string().regex(/^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$/).max(100);
const title = z.string().trim().min(1).max(200).regex(/^[^\r\n]+$/);
const body = z.string().max(250000);
const record = z.object({ store, selector });
const edit = record.extend({ revision: z.string().regex(/^[a-f0-9]{64}$/) });
const output = z.record(z.string(), z.unknown());

export default function contribute(server: PluginServerContext) {
  server.handle(workspaces, async ({ query }, ctx) => {
    const result = await ctx.paseo.workspaces.list({
      filter: query ? { query } : undefined,
      page: { limit: 20 },
    });
    return { workspaces: result.entries.map(({ id, name }) => ({ id, name })) };
  });
  function action<S extends z.ZodRawShape>(
    name: string, description: string, schema: z.ZodObject<S>,
    run: (db: RecordStore, args: z.output<z.ZodObject<S>>) => object,
  ) {
    const input = schema.extend(scope.shape).strict();
    server.handle(defineRpc({ name, input, output }), async (args, ctx) => {
      const { workspaceId } = scope.parse(args);
      const selected = await ctx.paseo.workspaces.ref(workspaceId).refresh();
      if (!selected?.workspaceDirectory || selected.archivingAt) throw new Error("Workspace unavailable.");
      return { ...run(new RecordStore(selected.workspaceDirectory, server.dataDir), args as z.output<z.ZodObject<S>>) };
    });
    return (workspaceId: string) => defineAgentTool({
      name, description, input: schema.strict(),
      async execute(args, { paseo }) {
        try {
          const selected = await paseo.workspaces.ref(workspaceId).refresh();
          if (!selected?.workspaceDirectory || selected.archivingAt) throw new Error("Workspace unavailable.");
          const result = { ...run(new RecordStore(selected.workspaceDirectory, server.dataDir), args) };
          return { text: JSON.stringify(result), structuredContent: result };
        } catch (error) {
          return { text: String(error), isError: true };
        }
      },
    });
  }

  const tools = [
    action("records_list", "List records by store and status with next numbers.", z.object({}), (db) => ({ stores: db.list() })),
    action("records_search", "Search titles and Markdown across all stores.", z.object({
      query: z.string().trim().min(1).max(500),
    }), (db, args) => ({ stores: db.list(args.query) })),
    action("records_open", "Read a record and its revision.", record, (db, args) => db.open(args.store, args.selector)),
    action("records_create", "Create a numbered Markdown record. ADRs need Consequences.", z.object({
      store, title, slug, body,
    }), (db, args) => db.create(args.store, args.title, args.slug, args.body)),
    action("records_update", "Replace record body beneath the title and status.", edit.extend({ body }),
      (db, args) => db.edit(args.store, args.selector, args.revision, { body: args.body })),
    action("records_status", "Set status. Superseded ADRs require a replacement number.", edit.extend({
      status: z.string().trim().toLowerCase().max(40), replacement: number.optional(),
    }), (db, args) => db.edit(args.store, args.selector, args.revision, args)),
    action("records_rename", "Rename a numbered record and update its index link.", edit.extend({ slug }),
      (db, args) => db.edit(args.store, args.selector, args.revision, args)),
    action("records_prd_checklist", "Show missing sections before a PRD can become Planned.", z.object({ selector }),
      (db, args) => {
        const prd = db.open("prds", args.selector);
        return { revision: prd.revision, status: prd.status, missing: prd.missing, ready: !prd.missing.length };
      }),
  ];

  return server.addHook("agent.open.before", async ({ request }) => {
    const workspaceId = request.workspaceId;
    if (!workspaceId || request.purpose !== "interactive" || !request.capabilities.tools) return;
    const existing = new Set(request.tools.map((tool) => tool.name));
    return {
      ...request,
      tools: [...request.tools, ...tools.map((make) => make(workspaceId)).filter((tool) => !existing.has(tool.name) && !request.capabilities.disabledTools.includes(tool.name))],
    };
  });
}
