// Only the bundled copy advertises local handoff support. Keep the upstream checkout unchanged.
import { copyFileSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { validatePluginMetadata } from "./plugin-host/metadata.mjs";

// These RPCs handle sign-in material or return live login challenges. Keep them in the account UI.
const privateActions = [
  "subscriptions.state",
  "subscriptions.login.start",
  "subscriptions.login.code",
  "subscriptions.login.cancel",
  "subscriptions.accounts.api.add",
  "subscriptions.accounts.api.update",
  "subscriptions.accounts.azure.add",
  "subscriptions.accounts.azure.update",
  "subscriptions.accounts.bedrock.add",
  "subscriptions.accounts.bedrock.update",
  "subscriptions.accounts.proxy",
  "subscriptions.accounts.vertex.save",
  "subscriptions.accounts.import",
  "subscriptions.accounts.pi.import",
];

function extend(file: string, edits: [string, string][]) {
  let source = readFileSync(file, "utf8");
  for (const [anchor, addition] of edits) {
    if (source.split(anchor).length !== 2) throw new Error("Check the bundled Subscriptions import contract in " + file);
    source = source.replace(anchor, () => anchor + addition);
  }
  writeFileSync(file, source);
}

export function stageSubscriptionImport(root: string) {
  const path = join(root, "paseo-plugin.json");
  const manifest = JSON.parse(readFileSync(path, "utf8"));
  manifest.managerActions ??= {};
  for (const id of privateActions) {
    manifest.managerActions[id] = { ...manifest.managerActions[id], hidden: true };
  }
  validatePluginMetadata(manifest, path);
  writeFileSync(path, JSON.stringify(manifest, null, 2) + "\n");
  copyFileSync(new URL("./subscription-handoff.ts", import.meta.url), join(root, "server/subscription-handoff.ts"));
  extend(join(root, "shared/model.ts"), [
    ["browserSignIn: z.boolean().default(true),", "\n  localSignInImport: z.boolean().optional(),"],
  ]);
  extend(join(root, "server/service.ts"), [
    ['import { lstat, mkdir, stat } from "node:fs/promises";', '\nimport { signInTicket } from "./subscription-handoff";'],
    ["browserSignIn: this.browserSignIn,", "\n      localSignInImport: true,"],
    ["async importAccount(input: string): Promise<string> {", handoff],
  ]);
}

// Reuse the plugin's account transaction, identity checks, duplicate policy and unfinished-home cleanup.
// A request can consume only a single private file staged by this computer, never a caller-supplied file.
const handoff = String.raw`
    const ticket = signInTicket(dataDir(), input);
    if (ticket) {
      const { family } = ticket;
      const fail = () => new Error("Could not import this sign-in. Sign in again instead.");
      try {
        const adapter = this.adapters[family];
        await mkdir(homesDir(), { recursive: true, mode: 0o700 });
        const id = await this.withNewHome(family, async (id, home) => {
          await ticket.consume(home);
          if (family === "claude" && await claudeCliCredentialConflict(home)) throw fail();
          await adapter.prepareHome(home);
          const identity = await adapter.identity(home);
          if (!identity.signedIn || !identity.identity || identity.plan === "API key") throw fail();
          await this.accountSettings.run(() => this.store.update((draft) => {
            if (findAccount(draft, id) || managedLoginDuplicate(draft, family, identity)) throw fail();
            const account = newAccount({ id, family, kind: "managed", home });
            draft.accounts.push(account);
            applyIdentity(account, identity, draft);
            enforceSubscriptionLoginPair(draft, account, adapter.portable);
            delete draft.cleanup[home];
          }));
        });
        await this.placeHomes().catch(() => {});
        await this.refreshLaunchers().catch(() => {});
        return id;
      } catch {
        throw fail();
      }
    }`;
