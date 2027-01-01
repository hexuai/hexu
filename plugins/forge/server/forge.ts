import type { Change, DiffLine, Provider, Revision, ReviewFile, State, Verdict } from "../shared/types";

export function diffLines(patch: string): DiffLine[] {
  let oldLine = 0;
  let newLine = 0;
  let inHunk = false;
  return patch.split("\n").map((text, index) => {
    const header = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(text);
    if (header) {
      oldLine = Number(header[1]);
      newLine = Number(header[2]);
      inHunk = true;
    }
    const prefix = text[0];
    return {
      index, text,
      old: inHunk && (prefix === "-" || prefix === " ") ? oldLine++ : null,
      new: inHunk && (prefix === "+" || prefix === " ") ? newLine++ : null,
    };
  });
}

export function repositories(value: string | undefined, provider: Provider): string[] {
  const pattern = provider === "github"
    ? /^[\w.-]+\/[\w.-]+$/
    : /^[\w.-]+(?:\/[\w.-]+)+$/;
  const entries = (value ?? "").split(",").map((entry) => entry.trim()).filter(Boolean);
  return [...new Set(entries.filter((entry) =>
    pattern.test(entry) && entry.split("/").every((part) => part !== "." && part !== ".."),
  ))];
}

type JsonObject = Record<string, any>;
type Fetch = (url: string, init: RequestInit) => Promise<Response>;

export class Forge {
  private readonly root: string;
  private readonly webRoot: string;

  constructor(
    readonly provider: Provider,
    project: string,
    private readonly token: string,
    private readonly fetcher: Fetch = fetch,
  ) {
    this.webRoot = "https://" + (provider === "github" ? "github.com/" : "gitlab.com/")
      + project.split("/").map(encodeURIComponent).join("/");
    this.root = provider === "github"
      ? "https://api.github.com/repos/" + project.split("/").map(encodeURIComponent).join("/") + "/pulls"
      : "https://gitlab.com/api/v4/projects/" + encodeURIComponent(project) + "/merge_requests";
  }

  private async call(path: string, body?: object): Promise<Response> {
    const headers: Record<string, string> = { Accept: "application/json" };
    if (this.provider === "github") {
      headers.Authorization = "Bearer " + this.token;
      headers["X-GitHub-Api-Version"] = "2022-11-28";
    } else {
      headers["PRIVATE-TOKEN"] = this.token;
    }
    let response: Response;
    try {
      response = await this.fetcher(this.root + path, {
        headers: body ? { ...headers, "Content-Type": "application/json" } : headers,
        method: body ? "POST" : "GET",
        body: body ? JSON.stringify(body) : undefined,
        redirect: "error",
        signal: AbortSignal.timeout(15_000),
      });
    } catch {
      throw new Error("Could not reach forge. Check the forge before retrying a write.");
    }
    if (!response.ok) throw new Error("Forge request failed (HTTP " + response.status + ").");
    return response;
  }

  private async items(path: string, page: number, perPage: number) {
    const separator = path.includes("?") ? "&" : "?";
    const response = await this.call(path + separator + "per_page=" + perPage + "&page=" + page);
    const items = await response.json() as JsonObject[];
    const links = response.headers.get("link") ?? "";
    return { items, more: Boolean(response.headers.get("x-next-page")) || /rel="next"/.test(links) };
  }

  async inbox(state: State, page: number, search: string) {
    const github = this.provider === "github";
    const query = state === "all" && !github ? "" : "state=" + (!github && state === "open" ? "opened" : state) + "&";
    const sort = github ? "sort=updated&direction=desc" : "order_by=updated_at&sort=desc";
    const { items, more } = await this.items("?" + query + sort, page, 25);
    const needle = search.trim().toLowerCase();
    const changes: Change[] = items.map((item) => ({
      number: github ? item.number : item.iid,
      title: item.title,
      author: (github ? item.user?.login : item.author?.username) ?? "",
      url: this.webRoot + (github ? "/pull/" + item.number : "/-/merge_requests/" + item.iid),
    })).filter((item) => !needle || [item.title, item.author, String(item.number)].some((value) => value.toLowerCase().includes(needle)));
    return { changes, more };
  }

  async revision(number: number): Promise<Revision> {
    const item = await (await this.call("/" + number)).json() as JsonObject;
    const revision = this.provider === "github"
      ? { head: item.head?.sha, base: item.base?.sha, start: item.base?.sha, open: item.state === "open" }
      : { head: item.diff_refs?.head_sha, base: item.diff_refs?.base_sha, start: item.diff_refs?.start_sha, open: item.state === "opened" };
    if (![revision.head, revision.base, revision.start].every((sha) => /^[a-f0-9]{40}$/i.test(sha ?? ""))) {
      throw new Error("The forge has not prepared this revision yet.");
    }
    return revision;
  }

  async files(number: number, page: number) {
    const suffix = this.provider === "github" ? "/files" : "/diffs";
    const { items, more } = await this.items("/" + number + suffix, page, 25);
    const files: ReviewFile[] = items.map((item) => this.provider === "github"
      ? { path: item.filename, oldPath: item.previous_filename ?? item.filename, patch: item.patch ?? "" }
      : { path: item.new_path, oldPath: item.old_path, patch: item.diff ?? "" });
    return { files, more };
  }

  async comment(number: number, revision: Revision, file: ReviewFile, line: DiffLine, body: string) {
    const path = "/" + number;
    if (this.provider === "github") {
      await this.call(path + "/comments", {
        body, commit_id: revision.head, path: file.path,
        line: line.new ?? line.old, side: line.new === null ? "LEFT" : "RIGHT",
      });
      return;
    }
    await this.call(path + "/discussions", {
      body,
      position: {
        position_type: "text",
        base_sha: revision.base, start_sha: revision.start, head_sha: revision.head,
        old_path: file.oldPath, new_path: file.path,
        ...(line.old === null ? {} : { old_line: line.old }),
        ...(line.new === null ? {} : { new_line: line.new }),
      },
    });
  }

  async submit(number: number, revision: Revision, verdict: Verdict, body: string) {
    const path = "/" + number;
    if (this.provider === "github") {
      await this.call(path + "/reviews", { commit_id: revision.head, event: verdict.toUpperCase(), body });
    } else if (verdict === "approve") {
      await this.call(path + "/approve", { sha: revision.head });
    } else if (verdict === "comment") {
      await this.call(path + "/notes", { body });
    } else {
      throw new Error("Request changes is available for GitHub pull requests.");
    }
  }
}

export function revisionKey(revision: Revision): string {
  return [revision.base, revision.start, revision.head].join(":");
}
