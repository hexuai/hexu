// Exercise the packaging code that actually ships these plugins.
import { resolve } from "node:path";

const serverDir = process.env.HEXU_SERVER_REPO_DIR ?? resolve(import.meta.dir, "../../hexu-server");
const scripts = resolve(serverDir, "scripts");
export const { stageBundledPlugins } = await import(resolve(scripts, "stage-bundled-plugins.ts"));
export const { stageSubscriptionImport } = await import(resolve(scripts, "stage-subscription-import.ts"));
export const { signInTicket } = await import(resolve(scripts, "subscription-handoff.ts"));
export const { precompileBundledPlugins, sourceHash } = await import(resolve(scripts, "precompile-bundled-plugins.ts"));
