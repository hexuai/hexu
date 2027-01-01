import { parseArgs } from "node:util";
import { errors, Failure, operations, query, type Operation, type Row } from "./core.ts";

const version = "0.1.0";
const globals = [
  { name: "--output", short: "-o", type: "string", enum: ["auto", "json", "text"], description: "Output format (auto uses JSON when piped)" },
  { name: "--json", type: "boolean", description: "Use JSON output" },
  { name: "--help", short: "-h", type: "boolean", description: "Show help" },
  { name: "--version", type: "boolean", description: "Show version" },
];
const host = { name: "--host", type: "string", description: "Paseo URL, ghostex://local or mausbot://local (default HEXU_HOST or ws://127.0.0.1:6767/ws)" };
const paging = [
  { name: "--limit", type: "integer", description: "Page size from 1 to 100 (default 25)" },
  { name: "--cursor", type: "string", description: "Continue from next_cursor" },
  { name: "--fields", type: "string", description: "Select comma-separated fields from the command schema" },
];
const commands = Object.entries(operations).map(([name, op]) => ({
  name, description: op.description, effects: "read_only", output_kind: "data",
  args: "fields" in op ? [host, ...paging] : [host],
  ...("fields" in op ? {
    cardinality: "unbounded", output_fields: op.fields.map(name => ({ name, type: name === "enabled" ? "boolean" : "string" })),
    pagination: { style: "cursor", cursor_arg: "--cursor", limit_arg: "--limit", cursor_field: "next_cursor" },
    fields_arg: "--fields",
  } : {
    cardinality: "single",
    output_fields: [{ name: "name", type: "string" }, { name: "pinned", type: "boolean" },
      { name: "memoryCount", type: "integer" }, { name: "agentId", type: "string", nullable: true }],
  }),
}));
const schema = {
  clispec: "0.3", name: "hexu", version, description: "Inspect agent hosts and Manager through Hexu.",
  output: { tty: "text", piped: "json" }, global_args: globals,
  errors: Object.entries(errors).map(([kind, value]) => ({ kind, ...value })),
  commands: [...commands, {
    name: "schema", description: "Print the offline command contract", effects: "read_only",
    output_kind: "data", cardinality: "single", args: [], stdout_schema: { $ref: "https://clispec.dev/schema/v0.3.json" },
  }],
};

function usage(message: string): never { throw new Failure("usage", message); }

function help(path: string) {
  const selected = schema.commands.filter(c => !path || c.name === path || c.name.startsWith(path + " "));
  if (!selected.length) usage("Unknown command. Run hexu --help.");
  const args = new Set(selected.flatMap(c => c.args));
  console.log([
    schema.description, "", "Usage", "  hexu [options] <command>", "",
    ...selected.map(c => "  " + c.name.padEnd(20) + c.description), "", "Options",
    ...[...globals, ...args].map(a => "  " + (("short" in a && a.short ? a.short + ", " : "") + a.name).padEnd(20) + a.description),
    "", "Examples", "  hexu agent list --limit 5", "  hexu -o json manager status",
  ].join("\n"));
}

function parse(argv: string[]) {
  try {
    return parseArgs({ args: argv, allowPositionals: true, options: {
      output: { type: "string", short: "o" }, json: { type: "boolean" },
      help: { type: "boolean", short: "h" }, version: { type: "boolean" },
      host: { type: "string" }, cursor: { type: "string" }, limit: { type: "string" }, fields: { type: "string" },
    }});
  } catch {
    usage("Invalid option or missing value. Run hexu --help.");
  }
}

function text(value: unknown) {
  return String(value ?? "—").replace(/[\x00-\x1f\x7f-\x9f]/g, " ");
}

export async function main(argv: string[]) {
  let json = !process.stdout.isTTY;
  try {
    // Honor explicit output even if a later option is malformed.
    for (const [i, arg] of argv.entries()) {
      if (arg === "--json") json = true;
      const mode = arg === "--output" || arg === "-o" ? argv[i + 1] : arg.match(/^(?:--output=|-o)(.+)$/)?.[1];
      if (mode === "json" || mode === "text") json = mode === "json";
    }
    const { values, positionals } = parse(argv);
    if (values.output !== undefined && !["auto", "json", "text"].includes(values.output)) usage("Choose auto, text or json.");
    if (values.json && values.output === "text") usage("Choose either --json or --output text.");
    const name = positionals.join(" ");
    if (values.version) return console.log(version);
    if (values.help || !argv.length || positionals[0] === "help") return help(positionals[0] === "help" ? positionals.slice(1).join(" ") : name);
    const command = schema.commands.find(c => c.name === name);
    if (!command) usage("Unknown or missing command. Run hexu --help.");
    for (const key of Object.keys(values)) {
      if (![...globals, ...command.args].some(a => a.name === "--" + key)) usage("Unsupported option. Run hexu " + name + " --help.");
    }
    if (name === "schema") return console.log(JSON.stringify(schema, null, json ? 0 : 2));
    const limit = Number(values.limit ?? 25);
    if (!Number.isInteger(limit) || limit < 1 || limit > 100) usage("Choose a limit from 1 to 100.");
    const op = operations[name as Operation];
    const available: readonly string[] = "fields" in op ? op.fields : [];
    const fields = values.fields?.split(",") ?? [...available];
    if (!fields.every((f): f is keyof Row => available.includes(f))) usage("Choose fields from " + available.join(","));
    const target = values.host ?? process.env.HEXU_HOST ?? "ws://127.0.0.1:6767/ws";
    const result = await query(target, name as Operation, { limit, cursor: values.cursor });
    if ("items" in result) {
      const items = result.items.map(row => Object.fromEntries(fields.map(field => [field, row[field]])));
      if (json) return console.log(JSON.stringify({ items, next_cursor: result.next_cursor, truncated: result.next_cursor !== null }));
      console.log(fields.join("\t"));
      for (const item of items) console.log(fields.map(field => text(item[field])).join("\t"));
      if (result.next_cursor) console.error("Continue with --cursor", text(result.next_cursor));
    } else if (json) console.log(JSON.stringify(result));
    else for (const [key, value] of Object.entries(result)) console.log(key.padEnd(15), text(value));
  } catch (cause) {
    const { kind, message } = cause instanceof Failure ? cause :
      new Failure("unavailable", "Cannot read this host. Check the address, access, adapter dependencies and plugin availability.");
    const error = { kind, message, ...errors[kind] };
    console.error(json ? JSON.stringify({ error }) : message);
    process.exitCode = error.exit_code;
  }
}
