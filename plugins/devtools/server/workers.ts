export const pythonWorker = String.raw`
import ast
import contextlib
import json
import os
import sys
import traceback
import types

wire = os.fdopen(3, "w", encoding="utf8")
main = types.ModuleType("__main__")
sys.modules["__main__"] = main
cells = main.__dict__

class Capture:
    def __init__(self):
        self.text = ""
        self.truncated = False

    def write(self, text):
        remaining = 16384 - len(self.text)
        self.text += text[:remaining]
        self.truncated |= len(text) > remaining
        return len(text)

    def flush(self):
        pass

for line in sys.stdin:
    stdout, stderr = Capture(), Capture()
    result = None
    error = None
    try:
        with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr):
            tree = ast.parse(json.loads(line)["code"], filename="<cell>", mode="exec")
            tail = tree.body.pop() if tree.body and isinstance(tree.body[-1], ast.Expr) else None
            exec(compile(tree, "<cell>", "exec"), cells)
            if tail is not None:
                value = eval(compile(ast.Expression(tail.value), "<cell>", "eval"), cells)
                if value is not None:
                    result = repr(value)[:16384]
    except BaseException:
        error = traceback.format_exc()[-16384:]
    wire.write(json.dumps(dict(result=result, error=error, stdout=stdout.text,
                               stderr=stderr.text, truncated=stdout.truncated or stderr.truncated)) + "\n")
    wire.flush()
`;

export const javascriptWorker = String.raw`
import { createInterface } from "node:readline";
import { createContext, Script } from "node:vm";
import { Console } from "node:console";
import { Writable } from "node:stream";
import { inspect } from "node:util";
import { writeSync } from "node:fs";

const send = (text) => {
  const bytes = Buffer.from(text);
  let offset = 0;
  while (offset < bytes.length) offset += writeSync(3, bytes, offset);
};
let capture;
function writeTo(key, chunk) {
  if (!capture) return true;
  const text = String(chunk);
  const remaining = 16384 - capture[key].length;
  capture[key] += text.slice(0, remaining);
  capture.truncated ||= text.length > remaining;
  return true;
}
const stream = (key) => new Writable({
  write(chunk, _encoding, done) {
    writeTo(key, chunk);
    done();
  }
});
const context = createContext({
  console: new Console(stream("stdout"), stream("stderr")),
  process, Bun, require, Buffer, setTimeout, clearTimeout, setInterval, clearInterval,
  fetch, URL, TextEncoder, TextDecoder,
});
process.stdout.write = (chunk) => writeTo("stdout", chunk);
process.stderr.write = (chunk) => writeTo("stderr", chunk);
for await (const line of createInterface({ input: process.stdin, crlfDelay: Infinity })) {
  capture = { stdout: "", stderr: "", truncated: false };
  let result = null, error = null;
  try {
    const value = await new Script(JSON.parse(line).code, { filename: "<cell>" }).runInContext(context);
    if (value !== undefined) result = inspect(value, { depth: 3, maxArrayLength: 100, maxStringLength: 16384 }).slice(0, 16384);
  } catch (failure) {
    error = String(failure?.stack ?? failure).slice(0, 16384);
  }
  send(JSON.stringify({ ...capture, result, error }) + "\n");
  capture = undefined;
}
process.exit(0);
`;
