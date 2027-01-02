import { appendFileSync } from "node:fs";
import { Decoder, encodeFrame } from "../server/dap";

const decoder = new Decoder();
const trace = process.argv[2];
const output = (message: Record<string, unknown>) => process.stdout.write(encodeFrame(message));
let launch: Record<string, unknown> | undefined;
const reply = (request: Record<string, unknown>, body: Record<string, unknown> = {}) =>
  output({ type: "response", seq: 0, request_seq: request.seq, command: request.command, success: true, body });
const event = (name: string, body: Record<string, unknown> = {}) =>
  output({ type: "event", seq: 0, event: name, body });
process.on("SIGTERM", () => {
  appendFileSync(trace, "SIGTERM\n");
  process.exit(0);
});
process.stdin.on("data", (data) => decoder.push(Buffer.from(data), (request) => {
  const args = request.arguments as Record<string, unknown>;
  appendFileSync(trace, String(request.command) + "\n");
  switch (request.command) {
    case "initialize":
      reply(request, { supportsConfigurationDoneRequest: true });
      break;
    case "launch":
      launch = request;
      event("initialized");
      break;
    case "configurationDone":
      reply(request);
      reply(launch!);
      event("stopped", { threadId: 7, reason: "breakpoint" });
      break;
    case "setBreakpoints":
      reply(request, { breakpoints: (args.breakpoints as object[]).map((bp) => ({ ...bp, verified: true })) });
      break;
    case "continue":
      reply(request, { allThreadsContinued: true });
      event("continued");
      break;
    case "next":
      reply(request, { threadId: args.threadId });
      event("stopped", { threadId: 7, reason: "step" });
      break;
    case "stackTrace":
      reply(request, { stackFrames: [{ id: 21, name: "entrée", line: 10 }], threadId: args.threadId });
      break;
    case "scopes":
      reply(request, { scopes: [{ name: "Locals", variablesReference: 24 }] });
      break;
    case "variables":
      reply(request, { variables: [{ name: "counter", value: "41", variablesReference: 0 }] });
      break;
    case "evaluate":
      reply(request, { result: "42", variablesReference: 0, frameId: args.frameId });
      break;
    case "disconnect":
      reply(request, { terminateDebuggee: args.terminateDebuggee });
      break;
  }
}));
