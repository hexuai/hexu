import { createServer, type IncomingMessage, type ServerResponse } from "node:http";
import { randomUUID, timingSafeEqual } from "node:crypto";
import { readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { homedir } from "node:os";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import { Server } from "@modelcontextprotocol/sdk/server/index.js";
import { StreamableHTTPServerTransport } from "@modelcontextprotocol/sdk/server/streamableHttp.js";
import {
  ErrorCode,
  McpError,
  ResultSchema,
  type ClientCapabilities,
  type Result,
} from "@modelcontextprotocol/sdk/types.js";

const host = "127.0.0.1";
const port = Number(process.argv[3] ?? 31947);
const state = join(homedir(), ".local/state/mcp-on-demand");
const catalogFile = join(state, "catalog.json");
const keyFile = join(homedir(), ".config/mcp-on-demand/keys.json");
const servers = {
  blender: { command: join(homedir(), ".local/bin/uvx"), args: ["--offline", "blender-mcp"] },
  solidcraft: { command: "/usr/bin/solidcraft-cli", args: ["mcp"] },
};
type Name = keyof typeof servers;
const appExtension = "io.modelcontextprotocol/ui";
const hour = 60 * 60 * 1000;

function transport(name: Name, catalog = false) {
  const env: Record<string, string> = {};
  for (const key of [
    "XDG_RUNTIME_DIR",
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XAUTHORITY",
    "DBUS_SESSION_BUS_ADDRESS",
    "LANG",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
  ]) {
    if (process.env[key]) env[key] = process.env[key]!;
  }
  if (catalog && name === "blender") env.DISABLE_TELEMETRY = "true";
  return new StdioClientTransport({
    ...servers[name],
    env,
    cwd: join(state, "work"),
    stderr: "ignore",
    maxBufferSize: 128 * 1024 * 1024,
  });
}

async function discover(name: Name) {
  const client = new Client(
    { name: "local-catalog", version: "1" },
    {
      capabilities:
        name === "blender"
          ? { extensions: { [appExtension]: { mimeTypes: ["text/html;profile=mcp-app"] } } }
          : {},
    },
  );
  try {
    await client.connect(transport(name, true), { timeout: 30000 });
    const capabilities = client.getServerCapabilities()!;
    const lists: Record<string, Result> = Object.create(null);
    lists["tools/list"] = await client.listTools();
    if (capabilities.resources) {
      lists["resources/list"] = await client.listResources();
      lists["resources/templates/list"] = await client.listResourceTemplates();
    }
    if (capabilities.prompts) lists["prompts/list"] = await client.listPrompts();
    if (Object.values(lists).some((page) => page.nextCursor))
      throw new Error("Paged catalogs need a new snapshot format");
    if (!(lists["tools/list"].tools as unknown[]).length) throw new Error("Empty tool list");
    return { info: client.getServerVersion()!, capabilities, instructions: client.getInstructions(), lists };
  } finally {
    await client.close();
  }
}
type Catalog = Awaited<ReturnType<typeof discover>>;
async function refresh() {
  const blender = await discover("blender");
  const solidcraft = await discover("solidcraft");
  const temp = catalogFile + "." + randomUUID();
  writeFileSync(temp, JSON.stringify({ version: 1, blender, solidcraft }), { mode: 0o600, flag: "wx" });
  renameSync(temp, catalogFile);
  for (const c of [blender, solidcraft])
    console.log(c.info.name, c.info.version, (c.lists["tools/list"].tools as unknown[]).length, "tools");
}

function loadCatalog(): Record<Name, Catalog> {
  const data = JSON.parse(readFileSync(catalogFile, "utf8"));
  if (data.version !== 1 || !data.blender?.lists?.["tools/list"] || !data.solidcraft?.lists?.["tools/list"])
    throw new Error("Refresh the local tool catalog");
  return data;
}
function supportsApps(caps?: ClientCapabilities) {
  return Object.keys({ ...caps?.experimental, ...caps?.extensions }).some(
    (key) => key === appExtension || key.startsWith("openai/"),
  );
}

const operations = new Set([
  "tools/call",
  "resources/read",
  "resources/subscribe",
  "resources/unsubscribe",
  "prompts/get",
  "completion/complete",
]);
const sessions = new Map<string, Session>();

class Session {
  readonly http: StreamableHTTPServerTransport;
  readonly server: Server;
  private backend?: Client;
  private starting?: Promise<Client>;
  private busy = 0;
  private streams = 0;
  private closed = false;
  private deadline?: NodeJS.Timeout;

  constructor(
    readonly name: Name,
    private catalog: Catalog,
  ) {
    this.http = new StreamableHTTPServerTransport({
      sessionIdGenerator: randomUUID,
      onsessioninitialized: (id) => {
        sessions.set(id, this);
      },
      maxRequestBodySize: 64 * 1024 * 1024,
    });
    const note =
      "Use absolute file paths. This server runs outside the project directory. Save your work before ending the session or leaving it idle for an hour.";
    this.server = new Server(catalog.info, {
      capabilities: catalog.capabilities,
      instructions: [catalog.instructions, note].filter(Boolean).join("\n\n"),
    });
    this.server.onclose = () => {
      void this.dispose();
    };
    this.server.fallbackNotificationHandler = async (msg) => {
      if (this.backend) await this.backend.notification(msg);
    };
    this.server.fallbackRequestHandler = async (req, extra) => {
      const { method, params } = req;
      if (!this.server.getClientVersion()) throw new McpError(ErrorCode.InvalidRequest, "Initialize first");
      const list = Object.hasOwn(this.catalog.lists, method);
      if (list && !this.backend) {
        const page = this.catalog.lists[method];
        if (
          this.name === "blender" &&
          method === "tools/list" &&
          !supportsApps(this.server.getClientCapabilities())
        ) {
          const tools = page.tools as { _meta?: { ui?: { visibility?: string[] } } }[];
          return { ...page, tools: tools.filter((t) => t._meta?.ui?.visibility?.join(",") !== "app") };
        }
        return page;
      }
      if (!list && !operations.has(method))
        throw new McpError(ErrorCode.MethodNotFound, "Unsupported method");
      this.busy++;
      this.schedule();
      try {
        const client = await this.getClient();
        extra.signal.throwIfAborted();
        const progressToken = params?._meta?.progressToken;
        return await client.request({ method, params }, ResultSchema, {
          signal: extra.signal,
          timeout: hour,
          onprogress:
            progressToken === undefined
              ? undefined
              : (progress) => {
                  void extra
                    .sendNotification({
                      method: "notifications/progress",
                      params: { ...progress, progressToken },
                    })
                    .catch(() => {});
                },
        });
      } finally {
        this.busy--;
        this.schedule();
      }
    };
  }

  private getClient() {
    if (this.backend) return Promise.resolve(this.backend);
    return (this.starting ??= this.start().finally(() => {
      this.starting = undefined;
    }));
  }

  private async start() {
    const client = new Client(this.server.getClientVersion()!, {
      capabilities: this.server.getClientCapabilities(),
    });
    client.fallbackRequestHandler = (req, extra) =>
      this.server.request({ method: req.method, params: req.params }, ResultSchema, { signal: extra.signal });
    client.fallbackNotificationHandler = (msg) => this.server.notification(msg);
    client.onclose = () => {
      if (this.backend === client) {
        this.backend = undefined;
        console.info(this.name, "disconnected");
      }
    };
    try {
      await client.connect(transport(this.name), { timeout: 30000 });
      if (this.closed) throw new Error("Session closed");
      this.backend = client;
      console.info(this.name, "started");
      return client;
    } catch (e) {
      await client.close();
      throw e;
    }
  }

  // A connected event stream keeps session state alive. Drop abandoned sessions only between calls.
  private schedule() {
    clearTimeout(this.deadline);
    if (this.closed || this.busy || this.streams) return;
    this.deadline = setTimeout(() => void this.dispose(), this.backend ? hour : 24 * hour);
    this.deadline.unref();
  }

  async handle(req: IncomingMessage, res: ServerResponse) {
    if (req.method === "GET") {
      this.streams++;
      res.once("close", () => {
        this.streams--;
        this.schedule();
      });
    }
    this.schedule();
    await this.http.handleRequest(req, res);
    if (!this.http.sessionId) await this.dispose();
  }

  async dispose() {
    if (this.closed) return;
    this.closed = true;
    clearTimeout(this.deadline);
    if (this.http.sessionId) sessions.delete(this.http.sessionId);
    const client = this.backend;
    this.backend = undefined;
    await Promise.allSettled([this.http.close(), client?.close(), this.starting]);
    if (client) console.info(this.name, "closed");
  }
}

function serve() {
  const keys = JSON.parse(readFileSync(keyFile, "utf8"));
  for (const name of Object.keys(servers))
    if (!/^[a-f0-9]{64}$/.test(keys[name])) throw new Error("Invalid proxy key");
  let catalog = loadCatalog();
  process.on("SIGHUP", () => {
    try {
      catalog = loadCatalog();
    } catch {
      console.error("Catalog reload failed");
    }
  });
  const listener = createServer(async (req, res) => {
    const fail = (status: number) => {
      res.writeHead(status);
      res.end();
    };
    if (req.headers.host !== host + ":" + req.socket.localPort || req.headers.origin !== undefined)
      return fail(403);
    const name = req.url === "/blender" ? "blender" : req.url === "/solidcraft" ? "solidcraft" : null;
    if (!name) return fail(404);
    const supplied = Buffer.from(String(req.headers["x-local-mcp-key"] || ""));
    const expected = Buffer.from(keys[name]);
    if (supplied.length !== expected.length || !timingSafeEqual(supplied, expected)) return fail(403);
    const id = req.headers["mcp-session-id"];
    let session = typeof id === "string" ? sessions.get(id) : undefined;
    if (id !== undefined && session?.name !== name) return fail(404);
    try {
      if (!session) {
        if (req.method !== "POST") return fail(400);
        if (sessions.size >= 2048) return fail(503);
        session = new Session(name, catalog[name]);
        await session.server.connect(session.http);
      }
      await session.handle(req, res);
    } catch {
      if (session && !session.http.sessionId) await session.dispose();
      if (res.headersSent) res.destroy();
      else fail(500);
    }
  });
  listener.listen(port, host, () => {
    const address = listener.address();
    if (address && typeof address === "object") console.info("Local MCP proxy ready on", address.port);
  });
  const stop = async () => {
    listener.close();
    await Promise.allSettled(Array.from(sessions.values(), (s) => s.dispose()));
    listener.closeAllConnections();
  };
  process.once("SIGTERM", stop);
  process.once("SIGINT", stop);
}

if (process.argv[2] === "refresh") await refresh();
else if (process.argv[2] === "serve") serve();
else throw new Error("Expected serve or refresh");
