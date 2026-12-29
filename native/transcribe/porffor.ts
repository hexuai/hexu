// The part of the `transcribe-cpp` package that Paseo uses, backed by a precompiled libtranscribe on Porffor.
import { readFileSync } from "node:fs";
import { dlopen, suffix } from "node:ffi";
import { dirname, join } from "node:path";

const SYMBOLS = {
  tx_last_error: { return: "int32", arguments: ["buffer", "uint64"] },
  tx_open: { return: "int32", arguments: ["buffer", "buffer"] },
  tx_model_load: { return: "pointer", arguments: ["buffer", "int32"] },
  tx_transcribe: { return: "int32", arguments: ["pointer", "buffer", "int32", "buffer", "buffer", "uint64"] },
  tx_model_free: { return: "void", arguments: ["pointer"] },
};

let library;
function binding() {
  if (library) return library.functions;
  const root = dirname(process.execPath);
  const opened = dlopen(join(root, `libpaseo-transcribe.${suffix}`), SYMBOLS);
  const { version } = JSON.parse(readFileSync(join(root, "transcribe.json"), "utf8"));
  if (!opened.functions.tx_open(cString(join(root, "transcribe")), cString(version))) {
    throw new Error(`transcribe.cpp is unavailable (tp install fetches it): ${lastError(opened.functions)}`);
  }
  library = opened;
  return library.functions;
}

function cString(value) {
  return Buffer.from(`${value}\0`, "utf8");
}

function lastError(functions) {
  const out = Buffer.alloc(1024);
  functions.tx_last_error(out, out.byteLength);
  return out.toString("utf8", 0, out.indexOf(0));
}

/** One entry when the device setting is "gpu": the shim picks the GPU itself. */
export async function getAvailableBackendsAsync() {
  return [{ deviceType: "gpu" }];
}

export class TranscribeModel {
  #handle;

  static async load(path, options = {}) {
    const device = options.device ? 1 : options.backend === "cpu" ? 2 : 0;
    const handle = binding().tx_model_load(cString(path), device);
    if (!handle) throw new Error(lastError(binding()));
    const model = new TranscribeModel();
    model.#handle = handle;
    return model;
  }

  async transcribe(pcm, options = {}) {
    if (!this.#handle) throw new Error("transcribe.cpp model is disposed");
    const samples = Buffer.from(pcm.buffer, pcm.byteOffset, pcm.byteLength);
    const language = cString(options.language ?? "");
    let out = Buffer.alloc(16 * 1024);
    let length = binding().tx_transcribe(this.#handle, samples, pcm.length, language, out, out.byteLength);
    if (length >= out.byteLength) {
      out = Buffer.alloc(length + 1);
      length = binding().tx_transcribe(this.#handle, samples, pcm.length, language, out, out.byteLength);
    }
    if (length < 0) throw new Error(lastError(binding()));
    return { text: out.toString("utf8", 0, length) };
  }

  dispose() {
    if (this.#handle) binding().tx_model_free(this.#handle);
    this.#handle = null;
  }
}
