import { describe, expect, test } from "bun:test";
import { Decoder, encodeFrame } from "../server/dap";

describe("DAP framing", () => {
  test("handles UTF-8, bytewise splits and multiple frames", () => {
    const first = { type: "event", event: "stopped", body: { reason: "断点" } };
    const second = { type: "response", success: true };
    const bytes = Buffer.concat([encodeFrame(first), encodeFrame(second)]);
    const decoded: unknown[] = [];
    const decoder = new Decoder();
    for (const byte of bytes.subarray(0, 40)) {
      decoder.push(Buffer.from([byte]), (message) => decoded.push(message));
    }
    decoder.push(bytes.subarray(40), (message) => decoded.push(message));
    expect(decoded).toEqual([first, second]);
    expect(encodeFrame(first).toString()).toStartWith(`Content-Length: ${Buffer.byteLength(JSON.stringify(first))}\r\n\r\n`);
  });

  test.each([
    "Content-Length: -1\r\n\r\n",
    "Content-Length: 4194305\r\n\r\n",
    "Content-Length: 1\r\nContent-Length: 1\r\n\r\n",
    "Content-Length: 0\r\n\r\n",
    "Content-Length: 2\r\n\r\n[]",
    "Content-Length: 1\r\n\r\n{",
    "X".repeat(8193),
  ])("rejects invalid input", (input) => {
    expect(() => new Decoder().push(Buffer.from(input), () => {})).toThrow();
  });
});
