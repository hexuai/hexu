import { defineRpc } from "@getpaseo/plugin";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import { z } from "zod";
import { Forge, diffLines, repositories, revisionKey } from "./server/forge";
import { Store } from "./server/store";
import { FORGE_SUMMARY_DESCRIPTION, managerSummary } from "./shared/contracts";

const provider = z.enum(["github", "gitlab"]);
const project = z.string().min(1).max(512);
const number = z.number().int().positive().max(Number.MAX_SAFE_INTEGER);
const page = z.number().int().min(1).max(1000);
const selection = z.object({ provider, project });
const change = selection.extend({ number });
const snapshot = change.extend({ revision: z.string().regex(/^[a-f0-9:]{122}$/i) });
const file = snapshot.extend({ page, path: z.string().min(1).max(4096) });
const done = z.object({ ok: z.literal(true) });
const state = z.object({ viewed: z.array(z.string()), session: z.string().nullable() });
const line = z.object({ index: z.number(), text: z.string(), old: z.number().nullable(), new: z.number().nullable() });
const text = z.string().trim().max(10_000);

const projects = defineRpc({
  name: "forge.projects", input: z.object({}),
  output: z.object({ projects: z.array(selection) }),
});
const inbox = defineRpc({
  name: "forge.inbox",
  input: selection.extend({ state: z.enum(["open", "closed", "all"]), page, search: z.string().max(200) }),
  output: z.object({
    changes: z.array(z.object({ number, title: z.string(), author: z.string(), url: z.string() })),
    more: z.boolean(),
  }),
});
const files = defineRpc({
  name: "forge.files", input: change.extend({ page }),
  output: state.extend({ revision: z.string(), open: z.boolean(), paths: z.array(z.string()), more: z.boolean() }),
});
const diff = defineRpc({
  name: "forge.diff", input: file.extend({ offset: z.number().int().nonnegative().max(1_000_000) }),
  output: z.object({ lines: z.array(line), more: z.boolean() }),
});
const viewed = defineRpc({
  name: "forge.viewed", input: file.extend({ value: z.boolean() }), output: state,
});
const link = defineRpc({
  name: "forge.link", input: snapshot.extend({ session: z.string().min(1).max(200).nullable() }), output: state,
});
const comment = defineRpc({
  name: "forge.comment", input: file.extend({ index: z.number().int().nonnegative(), body: text.refine((value) => value.length > 0) }), output: done,
});
const submit = defineRpc({
  name: "forge.submit", input: snapshot.extend({ verdict: z.enum(["comment", "approve", "request_changes"]), body: text }), output: done,
});

export default function contribute(server: PluginServerContext) {
  const store = new Store(server.dataDir);
  const configured = {
    github: repositories(process.env.HEXU_FORGE_GITHUB_REPOS, "github"),
    gitlab: repositories(process.env.HEXU_FORGE_GITLAB_PROJECTS, "gitlab"),
  };
  const forge = (input: z.infer<typeof selection>) => {
    if (!configured[input.provider].includes(input.project)) throw new Error("Project is not configured.");
    const token = input.provider === "github" ? process.env.HEXU_FORGE_GITHUB_TOKEN : process.env.HEXU_FORGE_GITLAB_TOKEN;
    if (!token) throw new Error("Set the forge token in the daemon environment.");
    return new Forge(input.provider, input.project, token);
  };
  const key = (input: z.infer<typeof change>) => JSON.stringify([input.provider, input.project, input.number]);
  const current = async (api: Forge, input: z.infer<typeof snapshot>) => {
    const revision = await api.revision(input.number);
    if (revisionKey(revision) !== input.revision) throw new Error("Revision changed. Reopen the review.");
    return revision;
  };
  const locate = async (api: Forge, input: z.infer<typeof file>) => {
    const result = await api.files(input.number, input.page);
    const selected = result.files.find((entry) => entry.path === input.path);
    if (!selected) throw new Error("File is unavailable. Reopen the review.");
    return selected;
  };

  server.handle(projects, () => ({
    projects: (["github", "gitlab"] as const).flatMap((provider) =>
      configured[provider].map((project) => ({ provider, project }))),
  }));
  server.handle(inbox, (input) => forge(input).inbox(input.state, input.page, input.search));
  server.handle(files, async (input) => {
    const api = forge(input);
    const revision = revisionKey(await api.revision(input.number));
    const result = await api.files(input.number, input.page);
    const latest = await current(api, { ...input, revision });
    return { ...store.read(key(input), revision), open: latest.open, paths: result.files.map((file) => file.path), more: result.more };
  });
  server.handle(diff, async (input) => {
    const api = forge(input);
    const selected = await locate(api, input);
    await current(api, input);
    const lines = selected.patch ? diffLines(selected.patch) : [];
    return { lines: lines.slice(input.offset, input.offset + 80), more: input.offset + 80 < lines.length };
  });
  server.handle(viewed, async (input) => {
    const api = forge(input);
    await locate(api, input);
    await current(api, input);
    const review = store.read(key(input), input.revision);
    const paths = new Set(review.viewed);
    if (input.value) paths.add(input.path);
    else paths.delete(input.path);
    review.viewed = [...paths];
    store.update(key(input), review);
    return review;
  });
  server.handle(link, async (input) => {
    await current(forge(input), input);
    const review = store.read(key(input), input.revision);
    review.session = input.session === null ? null
      : "hexu://agent/" + encodeURIComponent(input.session) + "?host=" + encodeURIComponent(server.host.id);
    store.update(key(input), review);
    return review;
  });
  server.handle(comment, async (input) => {
    const api = forge(input);
    const selected = await locate(api, input);
    const revision = await current(api, input);
    const anchor = diffLines(selected.patch)[input.index];
    if (!revision.open) throw new Error("This review is closed.");
    if (!anchor || (anchor.old === null && anchor.new === null)) throw new Error("Select a line in the diff.");
    await api.comment(input.number, revision, selected, anchor, input.body);
    return { ok: true as const };
  });
  server.handle(submit, async (input) => {
    const api = forge(input);
    const revision = await current(api, input);
    if (!revision.open) throw new Error("This review is closed.");
    if (input.verdict !== "approve" && !input.body) throw new Error("Enter a review summary.");
    await api.submit(input.number, revision, input.verdict, input.body);
    return { ok: true as const };
  });
  server.handle(managerSummary, () => {
    try {
      const githubAuthConfigured = Boolean(process.env.HEXU_FORGE_GITHUB_TOKEN?.trim());
      const gitlabAuthConfigured = Boolean(process.env.HEXU_FORGE_GITLAB_TOKEN?.trim());
      const allProjects = (["github", "gitlab"] as const).flatMap((entryProvider) =>
        configured[entryProvider].map((entryProject) => ({
          provider: entryProvider,
          project: entryProject,
        })),
      );
      const localReviews = store.summarize();
      const warnings: string[] = [];
      if (configured.github.length > 0 && !githubAuthConfigured) {
        warnings.push("GitHub projects are configured without daemon authentication.");
      }
      if (configured.gitlab.length > 0 && !gitlabAuthConfigured) {
        warnings.push("GitLab projects are configured without daemon authentication.");
      }
      if (localReviews.unreadableCount > 0) {
        warnings.push(`${localReviews.unreadableCount} local review state file(s) could not be read.`);
      }
      if (localReviews.truncated) {
        warnings.push("Local review state summary reached the 500-file scan cap.");
      }
      return {
        version: 1 as const,
        id: "forge" as const,
        description: FORGE_SUMMARY_DESCRIPTION,
        status: "ok" as const,
        dataAt: new Date().toISOString(),
        summary: {
          configuredProjectCount: allProjects.length,
          providers: {
            github: {
              projectCount: configured.github.length,
              authConfigured: githubAuthConfigured,
              ready: configured.github.length > 0 && githubAuthConfigured,
            },
            gitlab: {
              projectCount: configured.gitlab.length,
              authConfigured: gitlabAuthConfigured,
              ready: configured.gitlab.length > 0 && gitlabAuthConfigured,
            },
          },
          projects: allProjects.slice(0, 25),
          localReviews: {
            trackedCount: localReviews.trackedCount,
            viewedFileCount: localReviews.viewedFileCount,
            linkedSessionCount: localReviews.linkedSessionCount,
            unreadableCount: localReviews.unreadableCount,
          },
        },
        ...(warnings.length > 0 ? { warnings } : {}),
      };
    } catch {
      return {
        version: 1 as const,
        id: "forge" as const,
        description: FORGE_SUMMARY_DESCRIPTION,
        status: "unavailable" as const,
        dataAt: null,
        reason: "Unable to read local Forge review state.",
      };
    }
  });
  return () => {};
}
