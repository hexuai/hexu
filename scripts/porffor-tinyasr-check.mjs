// Transcribes a recording with paseo-tinyasr to verify the packaged binary end to end.
//   porffor-tinyasr-check.mjs <paseo-tinyasr> <jfk.wav> <model.tzf> <silero_vad.onnx> [tinylid.bin]
import { spawn } from "node:child_process";
import { readFileSync } from "node:fs";

const [bin, wavPath, modelPath, vadPath, lidPath] = process.argv.slice(2);
if (!bin || !wavPath || !modelPath || !vadPath) {
  throw new Error("usage: porffor-tinyasr-check.mjs <paseo-tinyasr> <jfk.wav> <model.tzf> <silero_vad.onnx> [tinylid.bin]");
}

const wav = readFileSync(wavPath);
const data = wav.subarray(wav.indexOf("data") + 8);
const pcm = new Float32Array(data.length >> 1);
for (let i = 0; i < pcm.length; i++) pcm[i] = data.readInt16LE(i * 2) / 32768;

const args = [modelPath, vadPath, ...(lidPath ? [lidPath] : [])];
const child = spawn(bin, args, { stdio: ["pipe", "pipe", "pipe"] });
let received = Buffer.alloc(0);
let stderr = "";
const waiting = [];

const pump = () => {
  while (waiting.length > 0) {
    const nl = received.indexOf(10);
    if (nl < 0) return;
    const [status, sizeText] = received.toString("utf8", 0, nl).split(" ");
    const size = Number(sizeText);
    const end = nl + 1 + size;
    if (received.length < end) return;
    const body = received.toString("utf8", nl + 1, end);
    received = received.subarray(end);
    const { resolve, reject } = waiting.shift();
    if (status === "ok") resolve(body);
    else reject(new Error(body));
  }
};

const reply = () => new Promise((resolve, reject) => {
  waiting.push({ resolve, reject });
  pump();
});

child.stdout.on("data", (chunk) => {
  received = Buffer.concat([received, chunk]);
  pump();
});
child.stderr.on("data", (chunk) => {
  stderr += chunk.toString("utf8");
});
child.on("close", (code) => {
  while (waiting.length > 0) {
    waiting.shift().reject(new Error(`paseo-tinyasr exited with ${code}\n${stderr}`.trim()));
  }
});

const langs = await reply();
console.log(`loaded langs: ${langs}`);

const runMode = async (lang) => {
  const resPromise = reply();
  child.stdin.write(`run ${pcm.length} ${lang} 2\n`);
  child.stdin.write(Buffer.from(pcm.buffer, pcm.byteOffset, pcm.byteLength));
  const body = await resPromise;
  const tab = body.indexOf("\t");
  const detectedLang = tab >= 0 ? body.slice(0, tab) : "";
  const text = tab >= 0 ? body.slice(tab + 1) : body;
  console.log(`${lang} (${detectedLang}): ${text}`);
  if (!text.toLowerCase().includes("ask not what your country")) {
    throw new Error(`wrong text for lang=${lang}: ${text}`);
  }
};

await runMode("en");
if (lidPath) {
  await runMode("-");
}
child.stdin.end();
