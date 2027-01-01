import { loadCounter } from "./host.ts";

const request = JSON.parse(process.argv[2]);
process.stdout.write(JSON.stringify(loadCounter("wasm-poc", "server")(request)));
