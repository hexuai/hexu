import assert from "node:assert/strict";
import { spawn } from "./pty.mjs";

const isWin = process.platform === "win32";
const pty = isWin
  ? spawn("cmd.exe", ["/V:ON", "/Q", "/C", "echo ready && set /p line= && echo received: !line!"])
  : spawn("/bin/sh", ["-c", "stty -echo; echo ready; read line; stty size; printf 'received: %s\\n' \"$line\""]);
let output = "";
let sent = false;
const limit = setTimeout(() => {
  pty.kill("SIGKILL");
  throw new Error("PTY timed out");
}, 5000);
pty.onData(data => {
  output += data;
  if (!sent && output.includes("ready")) {
    sent = true;
    pty.resize(100, 40);
    pty.write(isWin ? "porffor\r\n" : "porffor\n");
  }
});
pty.onExit(({ exitCode }) => {
  clearTimeout(limit);
  assert.equal(exitCode, 0);
  if (!isWin) assert.ok(output.includes("40 100"));
  assert.ok(output.includes("received: porffor"), `unexpected PTY output: ${JSON.stringify(output)}`);
  console.log("PTY spawn, I/O, resize, and exit passed");
});
